// PPS capture/period/count, trigger capture (rising only and both edges),
// event record contents, coincident PPS+trigger, burst FIFO reads,
// FIFO_LEVEL, overflow flagging and clear_overflow.
`timescale 1ns/1ps
`define TB_RECENT 6000
module tb;
`include "tb_common.vh"

localparam integer SEC = 4000;     // test "second" in ticks

reg [31:0] v, lo, hi;
reg [63:0] e[0:63];               // pin-edge tick values
reg [63:0] t;
reg [3:0]  typ, flags;
reg [23:0] seq;
reg [63:0] tk;
reg [31:0] ppsc;
integer i, n, k;

task pps_pulse(output [63:0] te);
    begin
        pin_edge_pps(1'b1, te);
        repeat (400) @(posedge tclk);
        pps = 1'b0;
    end
endtask

initial begin
    $display("== tb_capture");
    #(2000);
    wait_timebase;

    // ------------------------------------------------------------------
    // PPS: count, tick, period, latency
    // ------------------------------------------------------------------
    spi_read(R_PPS_PERIOD, v); check_eq(v, 0, "PPS_PERIOD 0 before any PPS");
    spi_read(R_PPS_COUNT, v);  check_eq(v, 0, "PPS_COUNT 0 before any PPS");

    pps_pulse(e[0]);
    repeat (SEC - 400 - 1) @(posedge tclk);
    spi_read(R_PPS_COUNT, v);    check_eq(v, 1, "PPS_COUNT after 1");
    spi_read(R_PPS_PERIOD, v);   check_eq(v, 0, "PPS_PERIOD 0 after one PPS");
    spi_read(R_PPS_TICK_LO, lo); spi_read(R_PPS_TICK_HI, hi);
    check_eq({hi, lo}, e[0] + LAT_CAPTURE, "PPS_TICK = pin-edge tick + 2");
    spi_read(R_STATUS, v);
    check(v[S_PPS_SEEN], "STATUS.pps_seen");
    check(v[S_RECENT], "STATUS.pps_recent");

    for (i = 1; i < 4; i = i + 1) begin
        pps_pulse(e[i]);
        repeat (SEC - 400 - 1) @(posedge tclk);
    end
    // periods: SEC exactly (edges are generated on the tick clock)
    spi_read(R_PPS_PERIOD, v);
    check_eq(v, e[3] - e[2], "PPS_PERIOD = edge spacing");
    check_eq(v, SEC, "PPS_PERIOD = 4000");
    spi_read(R_PPS_COUNT, v); check_eq(v, 4, "PPS_COUNT = 4");
    spi_read(R_PPS_TICK_LO, lo); spi_read(R_PPS_TICK_HI, hi);
    check_eq({hi, lo}, e[3] + LAT_CAPTURE, "PPS_TICK last edge");

    // 4 PPS records in the FIFO
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 4, "FIFO_LEVEL 4 (PPS records)");
    fifo_burst(16);
    for (i = 0; i < 4; i = i + 1) begin
        rec_fields(i, typ, flags, seq, tk, ppsc);
        check_eq(typ, 1, "PPS record type");
        check_eq(seq, i, "PPS record sequence");
        check_eq(tk, e[i] + LAT_CAPTURE, "PPS record tick");
        check_eq(ppsc, i + 1, "PPS record PPS_COUNT");
        check_eq(flags[0], 0, "PPS record no overflow flag");
        check_eq(flags[1], (i > 0), "PPS record pps_recent flag");
    end
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 0, "FIFO_LEVEL 0 after burst");
    // reading an empty FIFO returns 0 words and does not underflow
    fifo_burst(4);
    check_eq(fbuf[0], 0, "empty FIFO reads 0");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 0, "FIFO_LEVEL still 0");

    // ------------------------------------------------------------------
    // pps_recent expires after 1.5 s (6000 ticks here) without PPS
    // ------------------------------------------------------------------
    repeat (2200) @(posedge tclk);
    spi_read(R_STATUS, v); check(!v[S_RECENT], "pps_recent clears after 1.5 s");
    check(v[S_PPS_SEEN], "pps_seen stays set");

    // ------------------------------------------------------------------
    // Trigger capture: disabled -> nothing
    // ------------------------------------------------------------------
    pin_edge_trig(1'b1, t); repeat (20) @(posedge tclk); trig = 1'b0;
    repeat (20) @(posedge tclk);
    spi_read(R_TRIG_COUNT, v); check_eq(v, 0, "trigger ignored when disabled");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 0, "no record when disabled");

    // rising only
    spi_write(R_CONTROL, C_TRIG_IN);
    for (i = 0; i < 3; i = i + 1) begin
        pin_edge_trig(1'b1, e[2*i]);
        repeat (7 + i) @(posedge tclk);
        pin_edge_trig(1'b0, e[2*i+1]);
        repeat (13) @(posedge tclk);
    end
    spi_read(R_TRIG_COUNT, v); check_eq(v, 3, "TRIG_COUNT rising only");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 3, "FIFO_LEVEL 3 rising records");
    fifo_burst(12);
    for (i = 0; i < 3; i = i + 1) begin
        rec_fields(i, typ, flags, seq, tk, ppsc);
        check_eq(typ, 2, "rising record type");
        check_eq(seq, i, "rising sequence");
        check_eq(tk, e[2*i] + LAT_CAPTURE, "rising record tick");
        check_eq(ppsc, 4, "rising record PPS_COUNT");
        check_eq(flags, 0, "rising record flags (no recent)");
    end

    // both edges; pulse width measurable from records
    spi_write(R_CONTROL, C_TRIG_IN | C_TRIG_BOTH);
    pps_pulse(e[40]);                  // makes pps_recent true again
    for (i = 0; i < 4; i = i + 1) begin
        pin_edge_trig(1'b1, e[2*i]);
        repeat (2 + 3 * i) @(posedge tclk);
        pin_edge_trig(1'b0, e[2*i+1]);
        repeat (10) @(posedge tclk);
    end
    spi_read(R_TRIG_COUNT, v); check_eq(v, 11, "TRIG_COUNT both edges");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 9, "FIFO_LEVEL 1 PPS + 8 edges");
    fifo_burst(36);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(typ, 1, "PPS record first"); check_eq(ppsc, 5, "PPS_COUNT 5");
    for (i = 0; i < 8; i = i + 1) begin
        rec_fields(i + 1, typ, flags, seq, tk, ppsc);
        check_eq(typ, (i % 2) ? 3 : 2, "edge record type alternates");
        check_eq(seq, (i % 2) ? i / 2 : 3 + i / 2, "per-type sequence");
        check_eq(tk, e[i] + LAT_CAPTURE, "edge record tick");
        check_eq(ppsc, 5, "edge record PPS_COUNT");
        check_eq(flags, 4'b0010, "edge record flags pps_recent");
    end
    // widths from records equal pin widths
    for (i = 0; i < 4; i = i + 1)
        check_eq({fbuf[4*(2*i+2)+2], fbuf[4*(2*i+2)+1]} - {fbuf[4*(2*i+1)+2], fbuf[4*(2*i+1)+1]},
                 e[2*i+1] - e[2*i], "pulse width from rise/fall records");

    // ------------------------------------------------------------------
    // Coincident PPS and trigger edge (same tick): PPS record first, the
    // trigger record carries the PPS_COUNT that includes this PPS.
    // ------------------------------------------------------------------
    @(posedge tclk); #(pin_phase); pps = 1'b1; trig = 1'b1; e[0] = tb_tick;
    repeat (30) @(posedge tclk); pps = 1'b0; trig = 1'b0;
    repeat (10) @(posedge tclk);
    // coincident falling trigger edge with nothing else
    fifo_burst(12);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(typ, 1, "coincident: PPS record first");
    check_eq(tk, e[0] + LAT_CAPTURE, "coincident: PPS tick");
    check_eq(ppsc, 6, "coincident: PPS_COUNT 6");
    rec_fields(1, typ, flags, seq, tk, ppsc);
    check_eq(typ, 2, "coincident: trigger record second");
    check_eq(tk, e[0] + LAT_CAPTURE, "coincident: same tick");
    check_eq(ppsc, 6, "coincident: trigger sees the PPS of the same tick");
    rec_fields(2, typ, flags, seq, tk, ppsc);
    check_eq(typ, 3, "coincident: falling edge record");

    // ------------------------------------------------------------------
    // Partial burst: 4 words = 1 record popped; aborted word not popped
    // ------------------------------------------------------------------
    spi_write(R_CONTROL, C_TRIG_IN);
    for (i = 0; i < 3; i = i + 1) begin
        pin_edge_trig(1'b1, e[i]); repeat (5) @(posedge tclk); trig = 1'b0;
        repeat (5) @(posedge tclk);
    end
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 3, "3 records queued");
    fifo_burst(4);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(tk, e[0] + LAT_CAPTURE, "single-record burst");
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 2, "level 2 after one record");
    // read 2 bytes into a word then raise CS: that word must not be popped
    spi_begin;
    begin : partial reg [7:0] r;
        spi_byte({1'b1, R_FIFO_DATA}, r); spi_byte(8'h00, r);
        spi_byte(8'h00, r); spi_byte(8'h00, r);
    end
    spi_end;
    spi_read(R_FIFO_LEVEL, v); check_eq(v, 2, "partial word not popped");
    fifo_burst(8);
    rec_fields(0, typ, flags, seq, tk, ppsc); check_eq(tk, e[1] + LAT_CAPTURE, "record 2 intact");
    rec_fields(1, typ, flags, seq, tk, ppsc); check_eq(tk, e[2] + LAT_CAPTURE, "record 3 intact");

    // ------------------------------------------------------------------
    // Overflow: 512 + 10 rising edges, no reads
    // ------------------------------------------------------------------
    spi_read(R_STATUS, v); check(!v[S_OVF], "no overflow yet");
    for (i = 0; i < 522; i = i + 1) begin
        @(posedge tclk); #(pin_phase); trig = 1'b1;
        repeat (3) @(posedge tclk); trig = 1'b0;
        repeat (3) @(posedge tclk);
    end
    repeat (10) @(posedge tclk);
    spi_read(R_STATUS, v);      check(v[S_OVF], "STATUS.fifo_overflow set");
    spi_read(R_FIFO_LEVEL, v);  check_eq(v, 512, "FIFO_LEVEL saturates at 512");
    spi_read(R_TRIG_COUNT, v);  n = v;
    // drain everything in one long burst and check sequence continuity
    fifo_burst(2048);
    k = 0;
    for (i = 0; i < 512; i = i + 1) begin
        rec_fields(i, typ, flags, seq, tk, ppsc);
        if (typ != 2 || flags[0] || (i > 0 && seq != fbuf[4*(i-1)][23:0] + 1)) k = k + 1;
    end
    check_eq(k, 0, "512 retained records in order, no overflow flag");
    spi_read(R_FIFO_LEVEL, v);  check_eq(v, 0, "drained");
    spi_read(R_STATUS, v);      check(v[S_OVF], "fifo_overflow sticky after drain");
    // next record carries overflow_before and a sequence gap of 10
    rec_fields(511, typ, flags, seq, tk, ppsc);
    k = seq;
    pin_edge_trig(1'b1, t); repeat (5) @(posedge tclk); trig = 1'b0;
    repeat (10) @(posedge tclk);
    fifo_burst(4);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(flags[0], 1, "overflow_before flag on first record after drops");
    check_eq(seq, k + 11, "sequence gap reveals 10 dropped records");
    // following record has no flag
    pin_edge_trig(1'b1, t); repeat (5) @(posedge tclk); trig = 1'b0;
    repeat (10) @(posedge tclk);
    fifo_burst(4);
    rec_fields(0, typ, flags, seq, tk, ppsc);
    check_eq(flags[0], 0, "overflow_before only once");
    // clear_overflow
    spi_write(R_CONTROL, C_TRIG_IN | C_CLR_OVF);
    spi_read(R_STATUS, v);  check(!v[S_OVF], "clear_overflow clears sticky bit");
    spi_read(R_CONTROL, v); check_eq(v, C_TRIG_IN, "clear_overflow self-clears");

    finish;
end
endmodule
