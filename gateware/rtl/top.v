// StratumZero gateware, iCE40UP5K-SG48.
// Register ABI: docs/fpga-spi-abi.md v1.1. Pins: boards/stratumzero/
// docs/integration/calibrator.pcf (port names below match it).
//
// Clock domains
//   clk_ctrl : SB_HFOSC 48 MHz / 2 = 24 MHz, always running (SPI register file, watchdog,
//              monitors, LED_OE_N)
//   clk_ocxo : OCXO_10M through SB_GB_IO (global), 10 MHz
//   clk_tick : timebase. USE_PLL=0 (default): clk_ocxo itself, TICK_HZ=10 MHz.
//              USE_PLL=1: SB_PLL40_CORE x8 = 80 MHz. On this board the PLL
//              cannot be used, because the UP5K PLL output occupies ball 35's
//              IO cell and GPS_PPS is an input on ball 35 (see ABI-NOTES.md).
//   FSPI_CLK : SPI front end only.
`default_nettype none
module top #(
    parameter [31:0]  BUILD_ID      = 32'h0000_0000,  // set with yosys chparam
    parameter integer USE_PLL       = 0,
    // Bench only: INTERNAL_TICK=1 runs the timebase from clk_ctrl (HFOSC/2, +-10 %)
    // instead of the OCXO, for boards with no oscillator fitted. Not a time reference.
    parameter integer INTERNAL_TICK = 0,
    parameter [31:0]  TICK_HZ       = (INTERNAL_TICK != 0) ? 32'd24_000_000 :
                                      (USE_PLL != 0) ? 32'd80_000_000 : 32'd10_000_000,
    parameter integer CTRL_HZ       = 24_000_000,   // HFOSC 48 MHz / 2
    parameter integer WDT_CYCLES    = 2 * CTRL_HZ,     // 2 s
    parameter integer OCXO_WIN_BITS = 16,
    parameter integer LOCK_CYCLES   = 4096,
    parameter integer FIFO_AW       = 9,               // 512 records
    parameter [31:0]  PPS_RECENT_TICKS = (TICK_HZ / 2) * 3,
    parameter integer HOLD_LSB      = 8,
    parameter integer WALK_SHIFT    = (USE_PLL != 0) ? 24 : (INTERNAL_TICK != 0) ? 22 : 21  // ~0.2 s per column
) (
    input  wire        FSPI_CLK,
    input  wire        FSPI_MOSI,
    input  wire        FSPI_CS,
    output wire        FSPI_MISO,
    input  wire        OCXO_10M,
    input  wire        GPS_PPS,
    input  wire        TRIGGER_IN,
    output wire        TRIGGER_OUT,
    output wire        LED_OE_N,
    output wire [15:0] LED_BITS
);
    // ------------------------------------------------------------------
    // Clocks
    // ------------------------------------------------------------------
    wire clk_ctrl;
    SB_HFOSC #(.CLKHF_DIV("0b01")) u_hfosc (
        .CLKHFPU(1'b1), .CLKHFEN(1'b1), .CLKHF(clk_ctrl)
    );

    wire clk_ocxo;
    SB_GB_IO #(.PIN_TYPE(6'b000001), .PULLUP(1'b0)) u_ocxo_gb (
        .PACKAGE_PIN(OCXO_10M), .GLOBAL_BUFFER_OUTPUT(clk_ocxo)
    );

    wire clk_tick;
    wire pll_lock;
    generate
        if (USE_PLL != 0) begin : g_pll
            // 10 MHz -> 80 MHz (icepll -i 10 -o 80): PFD 10 MHz, VCO 640 MHz
            SB_PLL40_CORE #(
                .FEEDBACK_PATH("SIMPLE"),
                .DIVR(4'b0000), .DIVF(7'b0111111), .DIVQ(3'b011),
                .FILTER_RANGE(3'b001)
            ) u_pll (
                .REFERENCECLK(clk_ocxo), .PLLOUTGLOBAL(clk_tick),
                .RESETB(1'b1), .BYPASS(1'b0), .LOCK(pll_lock)
            );
        end else if (INTERNAL_TICK != 0) begin : g_internal
            assign clk_tick = clk_ctrl;
            assign pll_lock = 1'b1;
        end else begin : g_nopll
            assign clk_tick = clk_ocxo;
            assign pll_lock = 1'b1;
        end
    endgenerate

    // Timebase source / 8 for the control-domain frequency monitor (no reset:
    // it only has to toggle while the source runs). With INTERNAL_TICK the
    // monitor watches clk_ctrl itself, so it always reads in range.
    wire clk_mon = (INTERNAL_TICK != 0) ? clk_ctrl : clk_ocxo;
    reg [2:0] ocxo_div = 3'd0;
    always @(posedge clk_mon) ocxo_div <= ocxo_div + 3'd1;

    // ------------------------------------------------------------------
    // Inputs: PPS and trigger sampled by the IO-cell input register
    // (first synchroniser stage, fixed aperture at the pad). No pull-ups;
    // the iCE40 has no pull-downs, so ball 35 is never pulled down.
    // ------------------------------------------------------------------
    wire pps_s1, trig_s1;
    SB_IO #(.PIN_TYPE(6'b000000), .PULLUP(1'b0)) u_pps_io (
        .PACKAGE_PIN(GPS_PPS), .INPUT_CLK(clk_tick), .CLOCK_ENABLE(1'b1),
        .D_IN_0(pps_s1)
    );
    SB_IO #(.PIN_TYPE(6'b000000), .PULLUP(1'b0)) u_trig_io (
        .PACKAGE_PIN(TRIGGER_IN), .INPUT_CLK(clk_tick), .CLOCK_ENABLE(1'b1),
        .D_IN_0(trig_s1)
    );

    // ------------------------------------------------------------------
    // SPI front end
    // ------------------------------------------------------------------
    wire [7:0]  spi_cmd;
    wire [31:0] spi_wdata, spi_rd_data;
    wire        spi_cmd_tog, spi_wr_tog, spi_ld_tog;
    spi_slave u_spi (
        .sck(FSPI_CLK), .cs_n(FSPI_CS), .mosi(FSPI_MOSI), .miso(FSPI_MISO),
        .cmd(spi_cmd), .cmd_tog(spi_cmd_tog), .wdata(spi_wdata),
        .wr_tog(spi_wr_tog), .ld_tog(spi_ld_tog), .rd_data(spi_rd_data)
    );

    // ------------------------------------------------------------------
    // Control <-> timebase wiring
    // ------------------------------------------------------------------
    wire        tick_rst, tick_hb;
    wire [1:0]  cfg_gen_gray;
    wire [7:0]  cfg_control;
    wire [15:0] cfg_pattern;
    wire [31:0] cfg_phase_inc, cfg_align_preset, cfg_width, cfg_period, cfg_phase_adj;
    wire [63:0] cfg_at, snap;
    wire        adj_tog, arm_tog, wd_expired, snap_tog, snap_ack_tog;
    wire [2:0]  snap_sel, drop_gray;
    wire        st_pps_seen, st_pps_recent, st_display_valid;
    wire                fifo_we;
    wire [FIFO_AW-1:0]  fifo_waddr, fifo_raddr;
    wire [127:0]        fifo_wdata, fifo_rdata;
    wire [FIFO_AW:0]    wrec_gray, rrec_gray;

    ctrl #(
        .BUILD_ID(BUILD_ID), .TICK_HZ(TICK_HZ), .CTRL_HZ(CTRL_HZ),
        .WDT_CYCLES(WDT_CYCLES), .OCXO_HZ((INTERNAL_TICK != 0) ? CTRL_HZ : 10_000_000),
        .OCXO_WIN_BITS(OCXO_WIN_BITS), .LOCK_CYCLES(LOCK_CYCLES),
        .USE_PLL(USE_PLL), .FIFO_AW(FIFO_AW)
    ) u_ctrl (
        .clk(clk_ctrl),
        .spi_cmd(spi_cmd), .spi_wdata(spi_wdata), .spi_cmd_tog(spi_cmd_tog),
        .spi_wr_tog(spi_wr_tog), .spi_ld_tog(spi_ld_tog), .spi_rd_data(spi_rd_data),
        .ocxo_div(ocxo_div[2]), .tick_hb(tick_hb), .pll_lock(pll_lock),
        .tick_rst(tick_rst),
        .cfg_gen_gray(cfg_gen_gray), .cfg_control(cfg_control),
        .cfg_pattern(cfg_pattern), .cfg_phase_inc(cfg_phase_inc),
        .cfg_align_preset(cfg_align_preset),
        .cfg_width(cfg_width), .cfg_period(cfg_period),
        .cfg_phase_adj(cfg_phase_adj), .cfg_at(cfg_at),
        .adj_tog(adj_tog), .arm_tog(arm_tog), .wd_expired(wd_expired),
        .snap_tog(snap_tog), .snap_sel(snap_sel), .snap(snap),
        .snap_ack_tog(snap_ack_tog),
        .tb_pps_seen(st_pps_seen), .tb_pps_recent(st_pps_recent),
        .tb_display_valid(st_display_valid), .drop_gray(drop_gray),
        .fifo_raddr(fifo_raddr), .fifo_rdata(fifo_rdata),
        .wrec_gray(wrec_gray), .rrec_gray(rrec_gray),
        .led_oe_n(LED_OE_N)
    );

    wire [15:0] led_bits;
    wire        trig_out;
    timebase #(
        .FIFO_AW(FIFO_AW), .PPS_RECENT_TICKS(PPS_RECENT_TICKS),
        .HOLD_LSB(HOLD_LSB), .WALK_SHIFT(WALK_SHIFT)
    ) u_tb (
        .clk(clk_tick), .rst_async(tick_rst),
        .pps_s1(pps_s1), .trig_s1(trig_s1),
        .cfg_gen_gray(cfg_gen_gray), .cfg_control(cfg_control),
        .cfg_pattern(cfg_pattern), .cfg_phase_inc(cfg_phase_inc),
        .cfg_align_preset(cfg_align_preset),
        .cfg_width(cfg_width), .cfg_period(cfg_period),
        .wd_expired_async(wd_expired), .adj_tog_async(adj_tog),
        .cfg_phase_adj(cfg_phase_adj), .arm_tog_async(arm_tog), .cfg_at(cfg_at),
        .snap_tog_async(snap_tog), .snap_sel(snap_sel), .snap(snap),
        .snap_ack_tog(snap_ack_tog),
        .st_pps_seen(st_pps_seen), .st_pps_recent(st_pps_recent),
        .st_display_valid(st_display_valid),
        .fifo_we(fifo_we), .fifo_waddr(fifo_waddr), .fifo_wdata(fifo_wdata),
        .wrec_gray(wrec_gray), .rrec_gray_async(rrec_gray), .drop_gray(drop_gray),
        .led_bits(led_bits), .trig_out(trig_out), .heartbeat(tick_hb)
    );

    event_ram #(.AW(FIFO_AW), .DW(128)) u_ram (
        .wclk(clk_tick), .we(fifo_we), .waddr(fifo_waddr), .wdata(fifo_wdata),
        .rclk(clk_ctrl), .raddr(fifo_raddr), .rdata(fifo_rdata)
    );

    // Outputs come straight from timebase registers (async-reset to 0 when
    // the timebase is stopped) and the control-domain OE register.
    assign LED_BITS    = led_bits;
    assign TRIGGER_OUT = trig_out;
endmodule
`default_nettype wire
