// Watchdog expiry and recovery; OCXO loss (outputs forced safe even though
// the timebase clock has stopped), OCXO wrong frequency, and recovery.
`timescale 1ns/1ps
`define TB_WDT 2400            /* 100 us at 24 MHz */
module tb;
`include "tb_common.vh"

reg [31:0] v;
reg [63:0] now, t;
realtime   t_kick, t_off;
integer    i;

task kick; begin spi_write(R_WATCHDOG, 32'h1); t_kick = $realtime; end endtask

task enable_outputs;     // pattern on LEDs, long trigger-out pulse
    begin
        spi_write(R_PATTERN, 32'hFFFF);
        spi_write(R_TO_WIDTH, 32'd1_000_000);
        spi_write(R_TO_PERIOD, 32'd0);
        spi_write(R_CONTROL, C_DISP_EN | C_MODE_PAT | C_TRIG_OUT);
        read_tick(now);
        spi_write(R_TO_AT_LO, now[31:0] + 32'd300);
        spi_write(R_TO_AT_HI, now[63:32]);
        kick;
        #(40000);
    end
endtask

initial begin
    $display("== tb_safety");
    #(2000);
    // ------------------------------------------------------------------
    // Watchdog
    // ------------------------------------------------------------------
    wait_timebase;
    if ($realtime < 110000.0) #(110000.0 - $realtime);
    spi_read(R_STATUS, v); check(v[S_WDT], "watchdog expired at boot when never kicked");
    kick;
    spi_read(R_STATUS, v); check(!v[S_WDT], "kick clears watchdog_expired");

    enable_outputs;
    check_eq(led, 16'hFFFF, "LEDs driven");
    check(oe_n === 1'b0, "OE low");
    check(trig_out === 1'b1, "trigger out high (long pulse)");
    // keep alive for a while with kicks every 50 us
    for (i = 0; i < 6; i = i + 1) begin #(50000); kick; end
    spi_read(R_STATUS, v); check(!v[S_WDT], "kicked watchdog not expired");
    check(oe_n === 1'b0 && trig_out === 1'b1, "outputs stay on while kicked");

    // stop kicking
    wait (oe_n === 1'b1);
    t_off = $realtime;
    $display("  watchdog fired %0.1f us after last kick", (t_off - t_kick) / 1000.0);
    check((t_off - t_kick) > 95000.0 && (t_off - t_kick) < 106000.0, "watchdog period (2400 ctrl cycles)");
    #(1000);
    check(trig_out === 1'b0, "watchdog forces TRIGGER_OUT low");
    check_eq(led, 16'h0, "watchdog blanks LED data");
    spi_read(R_STATUS, v);  check(v[S_WDT], "STATUS.watchdog_expired");
    spi_read(R_CONTROL, v); check_eq(v & (C_DISP_EN | C_TRIG_OUT), 0, "CONTROL enables forced off");
    check_eq(v & 32'h7E & ~C_TRIG_OUT, C_MODE_PAT, "other CONTROL bits kept");
    // still expired: enables written now are masked until the next kick
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_PAT);
    #(2000);
    check(oe_n === 1'b1, "display stays blank while expired");
    kick;
    spi_read(R_STATUS, v); check(!v[S_WDT], "kick clears expired");
    #(2000);
    check(oe_n === 1'b0, "display returns after kick when re-enabled");
    spi_write(R_CONTROL, 32'h0);
    kick;

    // ------------------------------------------------------------------
    // OCXO loss
    // ------------------------------------------------------------------
    enable_outputs;
    check(oe_n === 1'b0 && trig_out === 1'b1 && led == 16'hFFFF, "outputs on before OCXO loss");
    @(posedge ocxo); #(10);
    ocxo_en = 1'b0;               // clock stops (held high)
    t_off = $realtime;
    wait (oe_n === 1'b1 && trig_out === 1'b0 && led === 16'h0);
    $display("  outputs safe %0.2f us after OCXO stopped", ($realtime - t_off) / 1000.0);
    check(($realtime - t_off) < 4000.0, "outputs safe within 4 us of OCXO stop");
    kick;
    spi_read(R_STATUS, v);
    check(!v[S_OCXO], "ocxo_ok = 0");
    check(!v[S_PLL], "pll_locked = 0 (timebase clock not running)");
    check(!v[S_DV], "display_valid = 0");
    spi_read(R_ID, v);       check_eq(v, 32'h4743414C, "SPI works without OCXO");
    spi_write(R_SCRATCH, 32'h600DF00D);
    spi_read(R_SCRATCH, v);  check_eq(v, 32'h600DF00D, "scratch works without OCXO");
    spi_read(R_TICK_LO, v);  check_eq(v, 0, "TICK_LO reads 0 without timebase");
    spi_read(R_TICK_HI, v);  check_eq(v, 0, "TICK_HI reads 0 without timebase");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 0, "FIFO empty without timebase");
    for (i = 0; i < 4; i = i + 1) begin #(50000); kick; end
    check(oe_n === 1'b1 && trig_out === 1'b0 && led === 16'h0, "outputs stay safe");

    // recovery
    ocxo_en = 1'b1;
    for (i = 0; i < 6; i = i + 1) begin #(40000); kick; end
    spi_read(R_STATUS, v);
    check(v[S_OCXO] && v[S_PLL], "timebase back after OCXO returns");
    read_tick(t);
    check(t < 64'd4000, "tick counter restarted from 0 (new session)");
    #(2000);
    check(oe_n === 1'b0 && led == 16'hFFFF, "pattern display resumes (CONTROL kept)");
    check(trig_out === 1'b0, "trigger-out schedule cleared by timebase reset");

    // ------------------------------------------------------------------
    // OCXO at the wrong frequency (5 MHz): rejected
    // ------------------------------------------------------------------
    ocxo_half = 100.0;
    for (i = 0; i < 6; i = i + 1) begin #(40000); kick; end
    spi_read(R_STATUS, v);
    check(!v[S_OCXO], "5 MHz input rejected (ocxo_ok = 0)");
    check(oe_n === 1'b1 && led === 16'h0, "blank with bad OCXO frequency");
    ocxo_half = 50.0;
    for (i = 0; i < 6; i = i + 1) begin #(40000); kick; end
    spi_read(R_STATUS, v);
    check(v[S_OCXO], "10 MHz accepted again");

    finish;
end
endmodule
