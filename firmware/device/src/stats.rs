//! Bounded, allocation-free FreeRTOS task snapshots for stack sizing.

#[cfg(esp32s2)]
use esp_idf_svc::sys;
use serde::ser::{SerializeSeq, SerializeStruct};
use serde::{Serialize, Serializer};

// Above the expected task count, including the fixed HTTP worker pool. FreeRTOS
// returns zero rather than a partial snapshot if this capacity is exceeded.
const MAX_TASKS: usize = 32;
const NAME_BYTES: usize = 16; // CONFIG_FREERTOS_MAX_TASK_NAME_LEN, including NUL

#[derive(Clone, Copy, Default)]
struct Task {
    name: [u8; NAME_BYTES],
    high_water_bytes: u32,
}

impl Serialize for Task {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let end = self.name.iter().position(|&b| b == 0).unwrap_or(NAME_BYTES);
        let mut task = serializer.serialize_struct("Task", 2)?;
        task.serialize_field(
            "name",
            std::str::from_utf8(&self.name[..end]).unwrap_or("?"),
        )?;
        task.serialize_field("high_water_bytes", &self.high_water_bytes)?;
        task.end()
    }
}

pub struct Tasks {
    entries: [Task; MAX_TASKS],
    len: usize,
}

impl Serialize for Tasks {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.len))?;
        for task in &self.entries[..self.len] {
            seq.serialize_element(task)?;
        }
        seq.end()
    }
}

/// Minimum unused stack observed since task creation, in bytes. ESP-IDF's
/// Xtensa StackType_t is u8; multiply by its size to document the native units.
/// Stack sizes are omitted: this port's TaskStatus_t has no stack end pointer.
pub fn tasks() -> Tasks {
    #[allow(unused_mut)]
    let mut result = Tasks {
        entries: [Task::default(); MAX_TASKS],
        len: 0,
    };
    // The S3 emulator has two cores: suspending this core's scheduler would
    // not protect task name pointers from deletion on the other core. Leave
    // its snapshot empty instead of exposing dangling name pointers.
    #[cfg(esp32s2)]
    snapshot(&mut result);
    result
}

#[cfg(esp32s2)]
fn snapshot(result: &mut Tasks) {
    let mut statuses = [std::mem::MaybeUninit::<sys::TaskStatus_t>::uninit(); MAX_TASKS];
    // Keep task name pointers valid until copied. The nested suspension inside
    // uxTaskGetSystemState is supported by FreeRTOS. No allocation, logging, or
    // serialization occurs while the scheduler is suspended.
    unsafe {
        sys::vTaskSuspendAll();
        result.len = sys::uxTaskGetSystemState(
            statuses.as_mut_ptr().cast(),
            MAX_TASKS as _,
            std::ptr::null_mut(),
        ) as usize;
        for (out, status) in result.entries.iter_mut().zip(&statuses[..result.len]) {
            let status = status.assume_init_ref();
            if !status.pcTaskName.is_null() {
                for (i, byte) in out.name.iter_mut().enumerate() {
                    *byte = *status.pcTaskName.add(i) as u8;
                    if *byte == 0 {
                        break;
                    }
                }
            }
            out.high_water_bytes =
                status.usStackHighWaterMark as u32 * std::mem::size_of::<sys::StackType_t>() as u32;
        }
        sys::xTaskResumeAll();
    }
}
