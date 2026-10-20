// USE_PLL = 1 build variant (80 MHz tick from the x8 PLL). Not buildable on
// the current board (PPS on ball 35 blocks the PLL), kept working for a
// future revision: TICK_HZ, tick rate, PLL lock reporting, PPS capture
// latency in 80 MHz ticks, trigger-out timing, PLL loss on OCXO stop.
`timescale 1ns/1ps
`define TB_USE_PLL 1
module tb;
`include "tb_common.vh"

reg [31:0] v, lo, hi;
reg [63:0] t0, t1, e0, at, now;
reg [3:0]  typ, flags;
reg [23:0] seq;
reg [63:0] tk;
reg [31:0] ppsc;
reg [63:0] rise_t;
reg        last = 1'b0;
integer    nrise = 0;
always @(negedge tclk) begin
    if (trig_out && !last) begin rise_t = tb_tick; nrise = nrise + 1; end
    last = trig_out;
end

initial begin
    $display("== tb_pll (USE_PLL=1)");
    #(2000);
    wait_timebase;
    spi_read(R_TICK_HZ, v); check_eq(v, 32'd80_000_000, "TICK_HZ 80 MHz");
    spi_read(R_STATUS, v);  check(v[S_PLL], "pll_locked from SB_PLL40 LOCK");

    @(posedge ocxo); t0 = tb_tick;
    repeat (100) @(posedge ocxo); t1 = tb_tick;
    check_eq(t1 - t0, 800, "8 ticks per OCXO period");

    // PPS capture latency is 2 ticks of the 80 MHz clock
    pin_edge_pps(1'b1, e0);
    repeat (100) @(posedge tclk); pps = 1'b0;
    repeat (20) @(posedge tclk);
    spi_read(R_PPS_TICK_LO, lo); spi_read(R_PPS_TICK_HI, hi);
    check_eq({hi, lo}, e0 + LAT_CAPTURE, "PPS_TICK = edge + 2 (80 MHz ticks)");
    fifo_burst(4);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(typ, 1, "PPS record");
    check_eq(tk, e0 + LAT_CAPTURE, "PPS record tick");

    // trigger out exact at 80 MHz
    spi_write(R_CONTROL, C_TRIG_OUT);
    spi_write(R_TO_WIDTH, 8);
    read_tick(now);
    at = now + 4000;
    spi_write(R_TO_AT_LO, at[31:0]);
    spi_write(R_TO_AT_HI, at[63:32]);
    wait (nrise == 1);
    check_eq(rise_t, at, "trigger-out start tick exact at 80 MHz");

    // OCXO stop -> PLL loses lock -> safe
    spi_write(R_TO_WIDTH, 32'd10_000_000);
    read_tick(now);
    at = now + 4000;
    spi_write(R_TO_AT_LO, at[31:0]);
    spi_write(R_TO_AT_HI, at[63:32]);
    wait (nrise == 2);
    check(trig_out === 1'b1, "long pulse running");
    ocxo_en = 1'b0;
    #(5000);
    check(trig_out === 1'b0, "TRIGGER_OUT low after OCXO/PLL loss");
    spi_read(R_STATUS, v);
    check(!v[S_OCXO] && !v[S_PLL], "ocxo_ok and pll_locked drop");
    ocxo_en = 1'b1;
    #(200000);
    spi_read(R_STATUS, v);
    check(v[S_OCXO] && v[S_PLL], "relock after OCXO returns");
    finish;
end
endmodule
