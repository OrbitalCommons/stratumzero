// SPI link, identity registers, scratch, read-only/unknown handling, CONTROL
// readback, and 64-bit tick snapshot coherency across a 2^32 carry.
`timescale 1ns/1ps
module tb;
`include "tb_common.vh"

reg [31:0] v, lo, hi;
reg [63:0] t_before, t_after, t, prev;
integer i;

initial begin
    $display("== tb_regs");
    #(2000);

    // --- identity, before the timebase is up (control domain only) -------
    spi_read(R_ID, v);       check_eq(v, 32'h4743414C, "ID");
    spi_read(R_ABI, v);      check_eq(v, 32'h00010002, "ABI_VERSION");
    spi_read(R_BUILD, v);    check_eq(v, 32'hDEADBEEF, "BUILD_ID");
    spi_read(R_TICK_HZ, v);  check_eq(v, 32'd10_000_000, "TICK_HZ");

    // --- scratch ---------------------------------------------------------
    spi_write(R_SCRATCH, 32'h00000000); spi_read(R_SCRATCH, v); check_eq(v, 32'h00000000, "SCRATCH 0");
    spi_write(R_SCRATCH, 32'hFFFFFFFF); spi_read(R_SCRATCH, v); check_eq(v, 32'hFFFFFFFF, "SCRATCH ones");
    spi_write(R_SCRATCH, 32'hA5A55A5A); spi_read(R_SCRATCH, v); check_eq(v, 32'hA5A55A5A, "SCRATCH A5");
    spi_write(R_SCRATCH, 32'h12345678); spi_read(R_SCRATCH, v); check_eq(v, 32'h12345678, "SCRATCH 1234");
    // back-to-back read returns same value, unaffected by reads of others
    spi_read(R_ID, v); spi_read(R_SCRATCH, v); check_eq(v, 32'h12345678, "SCRATCH persist");

    // --- read-only and unknown addresses -----------------------------------
    spi_write(R_ID, 32'h0);           spi_read(R_ID, v);      check_eq(v, 32'h4743414C, "ID not writable");
    spi_write(R_ABI, 32'h0);          spi_read(R_ABI, v);     check_eq(v, 32'h00010002, "ABI not writable");
    spi_write(R_TICK_HZ, 32'h1);      spi_read(R_TICK_HZ, v); check_eq(v, 32'd10_000_000, "TICK_HZ not writable");
    spi_read(7'h7F, v);  check_eq(v, 32'h0, "unknown 0x7F reads 0");
    spi_read(7'h15, v);  check_eq(v, 32'h0, "unknown 0x15 reads 0");
    spi_read(7'h22, v);  check_eq(v, 32'h0, "unknown 0x22 reads 0");
    spi_write(7'h7F, 32'hFFFFFFFF);
    spi_read(R_SCRATCH, v); check_eq(v, 32'h12345678, "unknown write has no effect");
    spi_read(R_PHASE_ADJ, v); check_eq(v, 32'h0, "PHASE_ADJ write-only reads 0");
    spi_read(R_WATCHDOG, v);  check_eq(v, 32'h0, "WATCHDOG write-only reads 0");

    // --- writable config readback -----------------------------------------
    spi_write(R_PATTERN, 32'hFFFF1234);  spi_read(R_PATTERN, v);   check_eq(v, 32'h1234, "PATTERN 16 bit");
    spi_write(R_PHASE_INC, 32'hCAFEF00D); spi_read(R_PHASE_INC, v); check_eq(v, 32'hCAFEF00D, "PHASE_INC");
    spi_read(R_ALIGN_PRESET, v); check_eq(v, 32'h0, "ALIGN_PRESET reset 0");
    spi_write(R_ALIGN_PRESET, 32'h0AAB88A5); spi_read(R_ALIGN_PRESET, v); check_eq(v, 32'h0AAB88A5, "ALIGN_PRESET");
    spi_write(R_ALIGN_PRESET, 32'h0);
    spi_write(R_TO_WIDTH, 32'd77);  spi_read(R_TO_WIDTH, v);  check_eq(v, 32'd77, "TRIG_OUT_WIDTH");
    spi_write(R_TO_PERIOD, 32'd99); spi_read(R_TO_PERIOD, v); check_eq(v, 32'd99, "TRIG_OUT_PERIOD");
    spi_write(R_CONTROL, 32'hFF);   spi_read(R_CONTROL, v);   check_eq(v, 32'h7F, "CONTROL bit7 self-clears");
    spi_write(R_CONTROL, 32'h00);   spi_read(R_CONTROL, v);   check_eq(v, 32'h00, "CONTROL cleared");
    spi_write(R_PHASE_INC, 32'h0);

    // --- timebase ----------------------------------------------------------
    wait_timebase;
    spi_read(R_STATUS, v);
    check(v[S_OCXO], "STATUS.ocxo_ok");
    check(v[S_PLL], "STATUS.pll_locked");
    check(!v[S_PPS_SEEN], "STATUS.pps_seen clear");
    check(!v[S_OVF], "STATUS.fifo_overflow clear");
    check(!v[S_DV], "STATUS.display_valid clear (mode 0)");
    check(oe_n === 1'b1, "LED_OE_N high (blank) by default");
    check(led === 16'h0, "LED_BITS 0 by default");
    check(trig_out === 1'b0, "TRIGGER_OUT low by default");

    // tick reads fall inside the transaction window and advance
    t_before = tb_tick;
    spi_read(R_TICK_LO, lo);
    t_after = tb_tick;
    spi_read(R_TICK_HI, hi);
    t = {hi, lo};
    check(t >= t_before && t <= t_after, "TICK snapshot inside read window");
    read_tick(prev);
    read_tick(t);
    check(t > prev, "TICK advances");
    // rate: ~10 ticks per microsecond
    #(100000);
    read_tick(t_after);
    $display("  tick delta over 100 us + one read: %0d", t_after - t);
    check((t_after - t) > 64'd1000 && (t_after - t) < 64'd1120, "TICK rate ~10 MHz");

    // --- coherency across a carry out of bit 31 ----------------------------
    // Jump the counter to 0x00000001_FFFF_FC00 (between tick edges).
    @(negedge tclk);
    dut.u_tb.t3 = 16'h0000; dut.u_tb.t2 = 16'h0001;
    dut.u_tb.t1 = 16'hFFFF; dut.u_tb.t0 = 16'hFC00;
    prev = 64'h0;
    for (i = 0; i < 24; i = i + 1) begin
        t_before = tb_tick;
        spi_read(R_TICK_LO, lo);
        t_after = tb_tick;
        spi_read(R_TICK_HI, hi);
        t = {hi, lo};
        check(t >= t_before && t <= t_after, "coherent TICK across 2^32 carry");
        check(t > prev, "monotonic TICK across carry");
        prev = t;
    end
    check(prev[63:32] == 32'h2, "carry propagated into TICK_HI");
    // TICK_HI holds the value latched by the last TICK_LO read
    spi_read(R_TICK_LO, lo);
    @(negedge tclk);
    dut.u_tb.t2 = 16'h0055;
    #(2000);
    spi_read(R_TICK_HI, hi);
    check_eq(hi, 32'h2, "TICK_HI latched by TICK_LO, not live");
    spi_read(R_TICK_HI, hi);
    check_eq(hi, 32'h2, "TICK_HI re-read stable");
    read_tick(t);
    check(t[63:32] == 32'h55, "next TICK_LO latches new high word");

    // --- link robustness: aborted transaction ------------------------------
    spi_begin; begin : abort reg [7:0] r; spi_byte(8'h30, r); spi_byte(8'hAA, r); end
    cs_n = 1'b1; #(400);
    spi_read(R_SCRATCH, v); check_eq(v, 32'h12345678, "aborted write ignored");
    spi_read(R_ID, v);      check_eq(v, 32'h4743414C, "link ok after abort");

    // --- slow SPI clock and SCLK pause between bytes ------------------------
    spi_half = 500.0;
    spi_read(R_ID, v); check_eq(v, 32'h4743414C, "ID at 1 MHz SCK");
    spi_half = 50.0;

    finish;
end
endmodule
