// Display: PHASE_INC rate, word = 0 at PPS with pps_align (and the exact
// latency), hold-off of early wraps, holdover catch-up, PHASE_ADJ, pattern,
// walking one, blanking / LED_OE_N rules, DISPLAY_WORD readback.
`timescale 1ns/1ps
`define TB_RECENT 150000
module tb;
`include "tb_common.vh"

localparam integer SEC      = 100000;              // test "second" in ticks
localparam integer DISP_LAT = 4;                   // pin edge -> LED word 0, ticks
// word(T) = floor((T - e - 5) * INC / 2^32) for T >= e + 5 (e = pin-edge tick)
// round(2^48 / SEC)
localparam [31:0]  INC      = 32'd2814749767;

reg [31:0] v, inc;
reg [63:0] t, t0, t1;
reg [47:0] m0, m1, d;
reg [63:0] e_loc;
integer i, bad, k;

// ---------------------------------------------------------------------------
// Background PPS generator, edges on tick clock + pin_phase
// ---------------------------------------------------------------------------
reg        pps_run = 1'b0;
reg [63:0] pps_e = 0, pps_e_prev = 0;
integer    pps_n = 0;
integer    cnt = 0;
always @(posedge tclk) begin
    if (pps_run) begin
        cnt = cnt + 1;
        if (cnt >= SEC) begin
            cnt = 0;
            #(pin_phase);
            pps = 1'b1;
            pps_e_prev = pps_e;
            pps_e = tb_tick;
            pps_n = pps_n + 1;
        end else if (cnt == SEC / 10) begin
            pps = 1'b0;
        end
    end
end
task wait_pps; integer n0; begin n0 = pps_n; wait (pps_n != n0); end endtask

// expected word at tick T for a second that started (pin edge) at e
function [15:0] model(input [63:0] T, input [63:0] e, input [31:0] incv);
    reg [95:0] p;
    begin
        p = (T - e - DISP_LAT - 1) * incv;
        model = p[47:32];
    end
endfunction

// true 48-bit accumulator value inside the DUT
function [47:0] acc_now(input dummy);
    begin
        acc_now = {dut.u_tb.acc_hi, dut.u_tb.acc_lo} + {15'd0, dut.u_tb.acc_cy, 32'd0};
    end
endfunction

// check the whole second after edge e against the model (every tick)
task check_second(input [31:0] incv, input integer from, input integer to,
                  input [8*60-1:0] what);
    integer j, nbad;
    reg [63:0] e;
    begin
        e = pps_e;
        nbad = 0;
        @(negedge tclk);
        while (tb_tick < e + from) @(negedge tclk);
        while (tb_tick < e + to) begin
            if (led !== model(tb_tick, e, incv)) begin
                if (nbad < 3)
                    $display("    led %h model %h at +%0d", led, model(tb_tick, e, incv), tb_tick - e);
                nbad = nbad + 1;
            end
            @(negedge tclk);
        end
        check_eq(nbad, 0, what);
    end
endtask

initial begin
    $display("== tb_display");
    #(2000);
    wait_timebase;

    // ------------------------------------------------------------------
    // Time mode before any PPS: not valid, blank
    // ------------------------------------------------------------------
    spi_write(R_PHASE_INC, INC);
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_TIME | C_PPS_ALIGN);
    repeat (50) @(posedge tclk);
    spi_read(R_STATUS, v);
    check(!v[S_DV], "time mode not valid before PPS");
    check(oe_n === 1'b1, "LED_OE_N high before PPS");
    check(led === 16'h0, "LED_BITS 0 while invalid");

    pps_run = 1'b1;
    wait_pps;
    // transition: word 0 exactly DISP_LAT ticks after the pin edge
    @(negedge tclk); while (tb_tick < pps_e + DISP_LAT - 1) @(negedge tclk);
    @(negedge tclk);
    check_eq(led, 16'h0, "word 0 at pin edge + DISP_LAT");
    @(negedge tclk); @(negedge tclk);
    check_eq(led, model(tb_tick, pps_e, INC), "word counting after PPS");
    repeat (50) @(posedge tclk);
    spi_read(R_STATUS, v);
    check(v[S_DV], "display_valid after aligned PPS");
    #(200);
    check(oe_n === 1'b0, "LED_OE_N low when enabled and valid");

    // rate: whole second matches floor((T-e-5)*INC/2^32), tick by tick
    check_second(INC, DISP_LAT + 1, SEC + DISP_LAT, "second 1 word matches model every tick");
    // halfway point sanity
    wait_pps;
    @(negedge tclk); while (tb_tick < pps_e + DISP_LAT + SEC / 2) @(negedge tclk);
    check(led == 16'd32767 || led == 16'd32768, "word ~32768 at half second");
    spi_read(R_DISPLAY_WORD, v);
    check(v >= 32'd32768 && v <= 32'd32790, "DISPLAY_WORD readback tracks LEDs");
    // last ticks of the second reach 0xFFFE
    e_loc = pps_e;
    @(negedge tclk); while (tb_tick < e_loc + SEC + 2) @(negedge tclk);
    check(led >= 16'hFFFD, "word near 0xFFFF at end of second");
    wait_pps;
    @(negedge tclk); while (tb_tick < pps_e + DISP_LAT) @(negedge tclk);
    check_eq(led, 16'h0, "word 0 again at next PPS");

    $display("  .. rate/alignment done"); $fflush;
    // ------------------------------------------------------------------
    // Slightly fast increment: wrap held at 0xFFFF until the PPS
    // ------------------------------------------------------------------
    inc = INC + INC / 16000;            // ~4 LSB per second early
    spi_write(R_PHASE_INC, inc);
    wait_pps;                           // new inc in effect for this second
    check_second(inc, DISP_LAT + 1, SEC - 600, "fast inc: model until near end");
    bad = 0; k = 0;
    e_loc = pps_e;
    @(negedge tclk);
    while (tb_tick < e_loc + SEC + DISP_LAT) begin
        if (led == 16'hFFFF) k = k + 1;
        else if (k != 0) bad = bad + 1;          // left 0xFFFF before PPS
        @(negedge tclk);
    end
    check_eq(led, 16'h0, "fast inc: 0 at PPS");
    check(k > 0, "fast inc: held at 0xFFFF");
    check_eq(bad, 0, "fast inc: no premature wrap");

    // ------------------------------------------------------------------
    // Much too fast: hold expires after HOLD_LSB (8) LSBs, word catches up
    // with the free-running value (no lost LSBs), then PPS realigns
    // ------------------------------------------------------------------
    inc = INC + INC / 2000;             // ~33 LSB per second early
    spi_write(R_PHASE_INC, inc);
    wait_pps;
    check_second(inc, DISP_LAT + 1, SEC - 1200, "very fast inc: model early in second");
    // find the release from 0xFFFF and compare with the model (mod 2^16)
    @(negedge tclk);
    while (led != 16'hFFFF) @(negedge tclk);
    while (led == 16'hFFFF) @(negedge tclk);
    check(led == model(tb_tick, pps_e, inc) && led < 16'd16,
          "very fast inc: holdover catch-up equals free-running word");
    wait_pps;
    @(negedge tclk); while (tb_tick < pps_e + DISP_LAT) @(negedge tclk);
    check_eq(led, 16'h0, "very fast inc: realigned to 0 at PPS");

    // ------------------------------------------------------------------
    // Slow increment: no hold, jumps to 0 at PPS
    // ------------------------------------------------------------------
    inc = INC - INC / 16000;
    spi_write(R_PHASE_INC, inc);
    wait_pps;
    check_second(inc, DISP_LAT + 1, SEC + DISP_LAT, "slow inc: model for full second");
    @(negedge tclk);
    check_eq(led, 16'h0, "slow inc: 0 at PPS");
    spi_write(R_PHASE_INC, INC);

    $display("  .. hold/holdover done"); $fflush;
    // ------------------------------------------------------------------
    // PHASE_ADJ, free-running (pps_align = 0)
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_TIME);
    repeat (40) @(posedge tclk);
    spi_read(R_STATUS, v); check(v[S_DV], "valid without pps_align while PPS recent");
    @(negedge tclk); t0 = tb_tick; m0 = acc_now(0);
    spi_write(R_PHASE_ADJ, 32'h0001_0000);           // +1 display LSB
    repeat (20) @(posedge tclk);
    @(negedge tclk); t1 = tb_tick; m1 = acc_now(0);
    d = m1 - m0 - (t1 - t0) * INC;
    check_eq(d, 48'h0001_0000_0000, "PHASE_ADJ +0x10000 adds 1 LSB");
    @(negedge tclk); t0 = tb_tick; m0 = acc_now(0);
    spi_write(R_PHASE_ADJ, 32'hFFFF_0000);           // -1 LSB
    repeat (20) @(posedge tclk);
    @(negedge tclk); t1 = tb_tick; m1 = acc_now(0);
    d = m1 - m0 - (t1 - t0) * INC;
    check_eq(d, 48'hFFFF_0000_0000, "PHASE_ADJ -0x10000 subtracts 1 LSB");
    @(negedge tclk); t0 = tb_tick; m0 = acc_now(0);
    spi_write(R_PHASE_ADJ, 32'h1234_ABCD);
    repeat (20) @(posedge tclk);
    @(negedge tclk); t1 = tb_tick; m1 = acc_now(0);
    d = m1 - m0 - (t1 - t0) * INC;
    check_eq(d, 48'h1234_ABCD_0000, "PHASE_ADJ arbitrary value into bits 47..16");
    // PPS no longer touches the accumulator
    wait_pps;
    @(negedge tclk); while (tb_tick < pps_e + DISP_LAT + 2) @(negedge tclk);
    check(led > 16'd100, "no realign without pps_align");

    // ------------------------------------------------------------------
    // Pattern mode
    // ------------------------------------------------------------------
    spi_write(R_PATTERN, 32'h5555);
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_PAT);
    repeat (10) @(posedge tclk);
    check_eq(led, 16'h5555, "pattern 0x5555");
    #(300); check(oe_n === 1'b0, "OE low in pattern mode");
    spi_read(R_DISPLAY_WORD, v); check_eq(v, 32'h5555, "DISPLAY_WORD pattern");
    spi_write(R_PATTERN, 32'hAAAA);
    repeat (10) @(posedge tclk);
    check_eq(led, 16'hAAAA, "pattern 0xAAAA");
    spi_write(R_PATTERN, 32'h8001);
    repeat (10) @(posedge tclk);
    check_eq(led, 16'h8001, "pattern 0x8001");

    // ------------------------------------------------------------------
    // Walking one (WALK_SHIFT = 4 in the testbench)
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_WALK);
    repeat (10) @(posedge tclk);
    bad = 0;
    for (i = 0; i < 300; i = i + 1) begin
        @(negedge tclk);
        t = tb_tick - 1;
        if (led !== (16'h8000 >> t[7:4])) bad = bad + 1;
    end
    check_eq(bad, 0, "walking one follows tick[7:4], bit15 first");

    // ------------------------------------------------------------------
    // Blanking rules
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_MODE_PAT);                 // enable off
    repeat (10) @(posedge tclk); #(300);
    check(oe_n === 1'b1, "OE high when display_enable = 0");
    check_eq(led, 16'h0, "LED 0 when display_enable = 0");
    spi_read(R_STATUS, v); check(v[S_DV], "pattern mode itself is valid");
    spi_write(R_CONTROL, C_DISP_EN);                  // mode 0
    repeat (10) @(posedge tclk); #(300);
    check(oe_n === 1'b1, "OE high in mode 0");
    check_eq(led, 16'h0, "LED 0 in mode 0");
    spi_read(R_STATUS, v); check(!v[S_DV], "mode 0 not valid");

    // ------------------------------------------------------------------
    // Gray-coded time word (CONTROL bit 8): g = b ^ (b >> 1), every tick;
    // exactly one LED changes per step within the second. The re-zero at the
    // PPS is a resynchronisation: it is one LED from 0xFFFF, more if the word
    // had not quite reached 0xFFFF (it is 0xFFFE here: two LEDs).
    // ------------------------------------------------------------------
    spi_write(R_PHASE_INC, INC);
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_TIME | C_PPS_ALIGN | C_GRAY);
    spi_read(R_CONTROL, v);
    check_eq(v, C_DISP_EN | C_MODE_TIME | C_PPS_ALIGN | C_GRAY, "CONTROL reads back display_gray (bit 8)");
    wait_pps; wait_pps;
    begin : gray_blk
        reg [15:0] b, prev, x;
        integer nb, multi, steps;
        e_loc = pps_e; nb = 0; multi = 0; steps = 0;
        @(negedge tclk);
        while (tb_tick < e_loc + DISP_LAT + 1) @(negedge tclk);
        prev = led;
        while (tb_tick < e_loc + SEC + DISP_LAT + 2) begin
            if (tb_tick < e_loc + SEC + DISP_LAT) begin
                b = model(tb_tick, e_loc, INC);
                if (led !== (b ^ (b >> 1))) nb = nb + 1;
            end
            x = led ^ prev;
            if (x != 16'h0) begin
                steps = steps + 1;
                if ((x & (x - 16'h1)) != 16'h0 && tb_tick < e_loc + SEC) multi = multi + 1;   // >1 bit, inside the second
            end
            prev = led;
            @(negedge tclk);
        end
        check_eq(nb, 0, "gray: word = model ^ (model >> 1) every tick");
        check_eq(multi, 0, "gray: one LED changes per step within the second");
        check_eq(led, 16'h0, "gray: word 0 after the PPS");
        check(steps >= 65535, "gray: every step of the second is shown");
    end
    spi_read(R_DISPLAY_WORD, v);
    check(v[15:0] !== 16'hx, "DISPLAY_WORD readable in gray mode");
    // pattern and walking-one are not Gray-coded
    spi_write(R_PATTERN, 32'h0000_A5C3);
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_PAT | C_GRAY);
    repeat (20) @(posedge tclk); #(300);
    check_eq(led, 16'hA5C3, "gray bit leaves pattern mode alone");
    // back to binary
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_TIME | C_PPS_ALIGN);
    wait_pps; wait_pps;
    check_second(INC, DISP_LAT + 1, 2000, "binary again after clearing display_gray");

    // ------------------------------------------------------------------
    // ALIGN_PRESET (ABI 1.2): reloads acc_lo <= preset on PPS, advances
    // every tick's word by floor((preset + (T-e-5)*INC) / 2^32), and
    // bypasses the 0xFFFF early-wrap hold so 0xFFFF -> 0x0000 can roll
    // over ahead of the PPS and reload cleanly.
    // ------------------------------------------------------------------
    begin : preset_blk
        localparam [31:0] PRESET = 32'h8000_0000;   // +0.5 LSB advance
        reg [95:0] p;
        integer nbad, wrapped_early, glitch;
        spi_write(R_PHASE_INC, INC);
        spi_write(R_ALIGN_PRESET, PRESET);
        spi_write(R_CONTROL, C_DISP_EN | C_MODE_TIME | C_PPS_ALIGN);
        wait_pps; wait_pps;
        e_loc = pps_e;
        nbad = 0;
        @(negedge tclk);
        while (tb_tick < e_loc + DISP_LAT + 1) @(negedge tclk);
        while (tb_tick < e_loc + SEC + DISP_LAT) begin
            p = {64'd0, PRESET} + (tb_tick - e_loc - DISP_LAT - 1) * INC;
            if (led !== p[47:32]) begin
                if (nbad < 3)
                    $display("    preset led %h exp %h at +%0d", led, p[47:32], tb_tick - e_loc);
                nbad = nbad + 1;
            end
            @(negedge tclk);
        end
        check_eq(nbad, 0, "ALIGN_PRESET: word = floor((preset + (T-e-5)*INC)/2^32) every tick");

        // Verify 0xFFFF hold is bypassed when ALIGN_PRESET != 0 (compare with fast-inc test above
        // which used the exact same INC + INC/16000 and held at 0xFFFF until PPS):
        inc = INC + INC / 16000;
        spi_write(R_PHASE_INC, inc);
        spi_write(R_ALIGN_PRESET, 32'h0AAB_88A5);
        wait_pps; wait_pps;
        e_loc = pps_e;
        wrapped_early = 0; glitch = 0;
        @(negedge tclk);
        while (tb_tick < e_loc + SEC - 40) @(negedge tclk);
        while (tb_tick < e_loc + SEC + DISP_LAT + 2) begin
            if (tb_tick < e_loc + SEC + DISP_LAT + 1 && led == 16'h0000)
                wrapped_early = wrapped_early + 1;
            if (tb_tick == e_loc + SEC + DISP_LAT + 1 && led !== 16'h0000)
                glitch = glitch + 1;
            @(negedge tclk);
        end
        check(wrapped_early > 0, "ALIGN_PRESET: 0xFFFF -> 0x0000 wraps ahead of PPS (no hold)");
        check_eq(glitch, 0, "ALIGN_PRESET: PPS reloads cleanly to 0x0000");
        spi_write(R_PHASE_INC, INC);
        spi_write(R_ALIGN_PRESET, 32'd0);
    end

    // time mode loses validity when PPS stops for > 1.5 s
    spi_write(R_CONTROL, C_DISP_EN | C_MODE_TIME | C_PPS_ALIGN);
    wait_pps;
    repeat (20) @(posedge tclk); #(300);
    check(oe_n === 1'b0, "time mode displayed");
    pps_run = 1'b0;
    repeat (SEC * 3 / 2 + 50) @(posedge tclk); #(300);
    spi_read(R_STATUS, v);
    check(!v[S_RECENT], "pps_recent clears");
    check(!v[S_DV], "display_valid clears without PPS");
    check(oe_n === 1'b1, "OE high without PPS");
    check_eq(led, 16'h0, "LED 0 without PPS");
    // PHASE_INC = 0 is never valid
    pps_run = 1'b1;
    spi_write(R_PHASE_INC, 32'h0);
    wait_pps; repeat (20) @(posedge tclk);
    spi_read(R_STATUS, v); check(!v[S_DV], "PHASE_INC = 0 not valid");

    finish;
end
endmodule
