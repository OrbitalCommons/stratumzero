// Shared testbench harness: clocks, DUT, SPI master tasks, PPS/trigger
// generators, checking helpers. `include inside "module tb;".
//
// Configuration macros (define before the include):
//   TB_USE_PLL  0/1          TB_WDT     watchdog cycles (ctrl clock)
//   TB_RECENT   pps_recent window in ticks
`ifndef TB_USE_PLL
`define TB_USE_PLL 0
`endif
`ifndef TB_WDT
`define TB_WDT 1000000000
`endif
`ifndef TB_RECENT
`define TB_RECENT 300000
`endif

localparam [6:0] R_ID = 7'h00, R_ABI = 7'h01, R_BUILD = 7'h02, R_STATUS = 7'h03,
                 R_CONTROL = 7'h04, R_TICK_LO = 7'h05, R_TICK_HI = 7'h06,
                 R_TICK_HZ = 7'h07, R_PPS_COUNT = 7'h08, R_PPS_TICK_LO = 7'h09,
                 R_PPS_TICK_HI = 7'h0A, R_PPS_PERIOD = 7'h0B, R_TRIG_COUNT = 7'h0C,
                 R_PATTERN = 7'h10, R_PHASE_INC = 7'h11, R_PHASE_ADJ = 7'h12,
                 R_DISPLAY_WORD = 7'h13, R_ALIGN_PRESET = 7'h14,
                 R_TO_AT_LO = 7'h18, R_TO_AT_HI = 7'h19,
                 R_TO_WIDTH = 7'h1A, R_TO_PERIOD = 7'h1B, R_FIFO_LEVEL = 7'h20,
                 R_FIFO_DATA = 7'h21, R_SCRATCH = 7'h30, R_WATCHDOG = 7'h31;
// CONTROL bits
localparam [31:0] C_DISP_EN = 32'h01, C_MODE_TIME = 32'h02, C_MODE_PAT = 32'h04,
                  C_MODE_WALK = 32'h06, C_TRIG_IN = 32'h08, C_TRIG_BOTH = 32'h10,
                  C_TRIG_OUT = 32'h20, C_PPS_ALIGN = 32'h40, C_CLR_OVF = 32'h80,
                  C_GRAY = 32'h100;
// STATUS bits
localparam S_OCXO = 0, S_PLL = 1, S_PPS_SEEN = 2, S_OVF = 3, S_DV = 4, S_WDT = 5, S_RECENT = 6;
localparam integer LAT_CAPTURE = 2;   // documented capture latency, ticks

// ---------------------------------------------------------------------------
// Clocks and pins
// ---------------------------------------------------------------------------
reg  ocxo_en = 1'b1;
reg  ocxo = 1'b0;
real ocxo_half = 50.0;            // 10 MHz
always begin
    #(ocxo_half);
    if (ocxo_en) ocxo = ~ocxo;
end

reg  sck = 1'b0, cs_n = 1'b1, mosi = 1'b0;
wire miso;
reg  pps = 1'b0, trig = 1'b0;
wire trig_out, oe_n;
wire [15:0] led;

top #(
    .BUILD_ID(32'hDEADBEEF), .USE_PLL(`TB_USE_PLL), .WDT_CYCLES(`TB_WDT),
    .OCXO_WIN_BITS(10), .LOCK_CYCLES(64), .PPS_RECENT_TICKS(`TB_RECENT),
    .WALK_SHIFT(4)
) dut (
    .FSPI_CLK(sck), .FSPI_MOSI(mosi), .FSPI_CS(cs_n), .FSPI_MISO(miso),
    .OCXO_10M(ocxo), .GPS_PPS(pps), .TRIGGER_IN(trig), .TRIGGER_OUT(trig_out),
    .LED_OE_N(oe_n), .LED_BITS(led)
);

wire        tclk    = dut.clk_tick;
wire [63:0] tb_tick = dut.u_tb.tick;

// ---------------------------------------------------------------------------
// Checking
// ---------------------------------------------------------------------------
integer errors = 0;
integer checks = 0;
task check(input cond, input [8*100-1:0] msg);
    begin
        checks = checks + 1;
        if (!cond) begin
            errors = errors + 1;
            $display("  FAIL @%0t: %0s", $time, msg);
        end
    end
endtask
task check_eq(input [63:0] got, input [63:0] exp, input [8*100-1:0] msg);
    begin
        checks = checks + 1;
        if (got !== exp) begin
            errors = errors + 1;
            $display("  FAIL @%0t: %0s: got 0x%0h expected 0x%0h", $time, msg, got, exp);
        end
    end
endtask
task finish;
    begin
        if (errors == 0) $display("ALL TESTS PASSED (%0d checks)", checks);
        else             $display("TESTS FAILED: %0d of %0d checks", errors, checks);
        $finish;
    end
endtask

// ---------------------------------------------------------------------------
// SPI master, mode 0, 10 MHz
// ---------------------------------------------------------------------------
real spi_half = 50.0;
task spi_byte(input [7:0] tx, output [7:0] rx);
    integer i;
    begin
        for (i = 7; i >= 0; i = i - 1) begin
            mosi = tx[i];
            #(spi_half);
            sck = 1'b1;
            rx[i] = miso;
            #(spi_half);
            sck = 1'b0;
        end
    end
endtask
task spi_begin; begin cs_n = 1'b0; #(spi_half); end endtask
task spi_end;   begin #(spi_half); cs_n = 1'b1; #(4 * spi_half); end endtask

task spi_write(input [6:0] a, input [31:0] d);
    reg [7:0] r;
    begin
        spi_begin;
        spi_byte({1'b0, a}, r);
        spi_byte(d[31:24], r); spi_byte(d[23:16], r);
        spi_byte(d[15:8], r);  spi_byte(d[7:0], r);
        spi_end;
    end
endtask
task spi_read(input [6:0] a, output [31:0] d);
    reg [7:0] r;
    begin
        spi_begin;
        spi_byte({1'b1, a}, r);
        spi_byte(8'h00, r);
        spi_byte(8'h00, r); d[31:24] = r;
        spi_byte(8'h00, r); d[23:16] = r;
        spi_byte(8'h00, r); d[15:8]  = r;
        spi_byte(8'h00, r); d[7:0]   = r;
        spi_end;
    end
endtask

// Burst read of n words from FIFO_DATA into fbuf.
reg [31:0] fbuf [0:4095];
task fifo_burst(input integer n);
    reg [7:0] r;
    integer w;
    begin
        spi_begin;
        spi_byte({1'b1, R_FIFO_DATA}, r);
        spi_byte(8'h00, r);
        for (w = 0; w < n; w = w + 1) begin
            spi_byte(8'h00, r); fbuf[w][31:24] = r;
            spi_byte(8'h00, r); fbuf[w][23:16] = r;
            spi_byte(8'h00, r); fbuf[w][15:8]  = r;
            spi_byte(8'h00, r); fbuf[w][7:0]   = r;
        end
        spi_end;
    end
endtask

// Read a record (4 words) at fbuf[4*i] into fields
task rec_fields(input integer i, output [3:0] typ, output [3:0] flags,
                output [23:0] seq, output [63:0] tk, output [31:0] ppsc);
    begin
        typ   = fbuf[4*i][31:28];
        flags = fbuf[4*i][27:24];
        seq   = fbuf[4*i][23:0];
        tk    = {fbuf[4*i+2], fbuf[4*i+1]};
        ppsc  = fbuf[4*i+3];
    end
endtask

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------
reg [31:0] st;
task wait_timebase;
    integer k;
    begin
        st = 32'd0;
        for (k = 0; k < 400 && st[1:0] != 2'b11; k = k + 1) begin
            #(5000);
            spi_read(R_STATUS, st);
        end
        check(st[S_OCXO] && st[S_PLL], "timebase did not come up (ocxo_ok/pll_locked)");
        repeat (8) @(posedge tclk);
    end
endtask

task read_tick(output [63:0] t);
    reg [31:0] lo, hi;
    begin
        spi_read(R_TICK_LO, lo);
        spi_read(R_TICK_HI, hi);
        t = {hi, lo};
    end
endtask

// Edge on a pin a fixed delay after a tick-clock edge; returns the tick
// counter value at the moment of the pin edge.
real pin_phase = 20.0;
task pin_edge_pps(input v, output [63:0] t);
    begin @(posedge tclk); #(pin_phase); pps = v; t = tb_tick; end
endtask
task pin_edge_trig(input v, output [63:0] t);
    begin @(posedge tclk); #(pin_phase); trig = v; t = tb_tick; end
endtask

`ifndef TB_TIMEOUT_NS
`define TB_TIMEOUT_NS 400000000
`endif
initial begin
    $timeformat(-9, 1, " ns", 12);
    #(`TB_TIMEOUT_NS);
    $display("  FAIL: simulation timeout");
    errors = errors + 1;
    finish;
end
