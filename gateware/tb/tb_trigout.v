// Trigger-out scheduler: one-shot start tick and width, periodic start
// ticks/period/width, type-4 FIFO records, minimum width, disable/re-arm,
// past target never fires.
`timescale 1ns/1ps
module tb;
`include "tb_common.vh"

reg [31:0] v;
reg [63:0] now, at;
reg [3:0]  typ, flags;
reg [23:0] seq;
reg [63:0] tk;
reg [31:0] ppsc;
integer i, bad, k_loop;

// Edge recorder: tick value in the first cycle the output has its new level
reg [63:0] rise_t [0:255];
reg [63:0] fall_t [0:255];
integer    nrise = 0, nfall = 0;
reg        last = 1'b0;
always @(negedge tclk) begin
    if (trig_out && !last) begin rise_t[nrise] = tb_tick; nrise = nrise + 1; end
    if (!trig_out && last) begin fall_t[nfall] = tb_tick; nfall = nfall + 1; end
    last = trig_out;
end

task arm_at(input [63:0] a);
    begin
        spi_write(R_TO_AT_LO, a[31:0]);
        spi_write(R_TO_AT_HI, a[63:32]);
    end
endtask

initial begin
    $display("== tb_trigout");
    #(2000);
    wait_timebase;

    // ------------------------------------------------------------------
    // One-shot
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_TRIG_OUT);
    spi_write(R_TO_WIDTH, 5);
    spi_write(R_TO_PERIOD, 0);
    read_tick(now);
    at = now + 3000;
    arm_at(at);
    spi_read(R_TO_AT_LO, v); check_eq(v, at[31:0], "TRIG_OUT_AT_LO readback");
    spi_read(R_TO_AT_HI, v); check_eq(v, at[63:32], "TRIG_OUT_AT_HI readback");
    check(trig_out === 1'b0, "output low before AT");
    wait (nfall == 1);
    repeat (500) @(posedge tclk);
    check_eq(nrise, 1, "one-shot: exactly one pulse");
    check_eq(rise_t[0], at, "one-shot: output rises on the edge where TICK becomes AT");
    check_eq(fall_t[0] - rise_t[0], 5, "one-shot: width 5 ticks");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 1, "one-shot: one record");
    fifo_burst(4);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(typ, 4, "record type 4 (trigger-out start)");
    check_eq(seq, 0, "trigger-out sequence 0");
    check_eq(tk, at, "record tick = AT");

    // ------------------------------------------------------------------
    // Periodic, width 3, period 100
    // ------------------------------------------------------------------
    spi_write(R_TO_WIDTH, 3);
    spi_write(R_TO_PERIOD, 100);
    read_tick(now);
    at = now + 3000;
    arm_at(at);
    wait (nrise == 7);
    spi_write(R_CONTROL, 32'h0);            // stop: output forced low
    repeat (300) @(posedge tclk);
    bad = 0;
    for (i = 1; i < 7; i = i + 1) begin
        if (rise_t[i] != at + (i - 1) * 100) bad = bad + 1;
        if (fall_t[i] - rise_t[i] != 3)        bad = bad + 1;
    end
    check_eq(bad, 0, "periodic: starts at AT + k*PERIOD, width 3");
    check(nrise >= 7 && nrise <= 8, "periodic: stops when trig_out_enable cleared");
    i = nrise;
    repeat (500) @(posedge tclk);
    check_eq(nrise, i, "periodic: no pulses after disable");
    check(trig_out === 1'b0, "output low after disable");
    spi_read(R_FIFO_LEVEL, v);
    check(v == nrise - 1, "one record per pulse");
    fifo_burst(4 * (nrise - 1));
    bad = 0;
    for (i = 0; i < nrise - 1; i = i + 1) begin
        rec_fields(i, typ, flags, seq, tk, ppsc);
        if (typ != 4 || seq != i + 1 || tk != rise_t[i + 1]) bad = bad + 1;
    end
    check_eq(bad, 0, "periodic records: type 4, sequence, tick = rise");

    // ------------------------------------------------------------------
    // Width 0 behaves as 1, period 2 (fastest square-ish wave)
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_TRIG_OUT);
    spi_write(R_TO_WIDTH, 0);
    spi_write(R_TO_PERIOD, 2);
    i = nrise;
    read_tick(now);
    at = now + 3000;
    arm_at(at);
    wait (nrise == i + 5);
    spi_write(R_CONTROL, 32'h0);
    bad = 0;
    for (k_loop = i; k_loop < i + 5; k_loop = k_loop + 1) begin
        if (rise_t[k_loop] != at + (k_loop - i) * 2) bad = bad + 1;
        if (fall_t[k_loop] - rise_t[k_loop] != 1)    bad = bad + 1;
    end
    check_eq(bad, 0, "width 0 -> 1 tick, period 2");
    repeat (50) @(posedge tclk);
    // drain the many records produced (records may have overflowed: fine)
    spi_write(R_CONTROL, C_CLR_OVF);
    spi_read(R_FIFO_LEVEL, v);
    fifo_burst(4 * v);

    // ------------------------------------------------------------------
    // Armed while disabled: no pulse, no record
    // ------------------------------------------------------------------
    spi_write(R_TO_WIDTH, 4);
    spi_write(R_TO_PERIOD, 0);
    i = nrise;
    read_tick(now);
    arm_at(now + 2000);
    repeat (3000) @(posedge tclk);
    check_eq(nrise, i, "no pulse while trig_out_enable = 0");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 0, "no record while disabled");

    // ------------------------------------------------------------------
    // Target in the past never fires
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_TRIG_OUT);
    read_tick(now);
    arm_at(now - 10);
    repeat (5000) @(posedge tclk);
    check_eq(nrise, i, "past target does not fire");

    // ------------------------------------------------------------------
    // Re-arm replaces a pending target
    // ------------------------------------------------------------------
    read_tick(now);
    arm_at(now + 50000);
    read_tick(now);
    at = now + 2500;
    arm_at(at);
    wait (nrise == i + 1);
    check_eq(rise_t[i], at, "re-arm: new target used");
    repeat (60000) @(posedge tclk);
    check_eq(nrise, i + 1, "re-arm: old target discarded");

    finish;
end
endmodule
