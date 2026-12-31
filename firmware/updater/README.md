# sz-update

Updates a StratumZero over the network.

```
sz-update <device> <firmware.bin> [--calibration <file.json>]
sz-update <device> --calibration <file.json>
sz-update <device>                   show what the device is running
```

`<device>` is the device's address (shown on its display, for example `192.168.1.159`).
`<firmware.bin>` is `stratumzero-firmware-<version>.bin` from the same release as this tool.

What it does:

1. Checks that the file is a StratumZero firmware image and reads its version (and validates
   `--calibration <file.json>` up-front if provided).
2. Asks the device what it is running. If that is already this version, it skips uploading
   (`--force` uploads anyway).
3. Uploads the image. The device writes it to its spare firmware slot and verifies it.
4. Waits for the device to restart and confirms it is running the new version.
5. If `--calibration <file.json>` was given, posts it to `/api/calibration` and confirms
   it is persisted in NVS.

If the new firmware does not start, the device returns to its previous firmware by itself,
and `sz-update` says so. Allow about three minutes after an update for the oscillator to
warm up.

Options: `--calibration <file>`, `--force`, `--no-wait`, `--timeout <seconds>` (default 90),
`--version`, `--help`.
The exit status is 0 on success and 1 on any failure.

**macOS:** a downloaded copy is quarantined. Clear that once with
`xattr -d com.apple.quarantine sz-update`, or allow it in System Settings → Privacy & Security.

Built from `firmware/updater/` (`cargo build --release -p sz-update`).
