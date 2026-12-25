// Control domain (SB_HFOSC, always running).
//
//   * register file of docs/fpga-spi-abi.md, fed by the SCK-domain front end
//   * watchdog, OCXO-present / PLL-lock / timebase-alive monitors
//   * owns the timebase reset and LED_OE_N
//   * read side of the event FIFO, burst pops
//   * snapshot requests into the timebase domain (toggle handshake)
//
// CDC summary (see README.md):
//   SCK -> ctrl  : cmd/wdata held stable by the SPI front end, announced by
//                  toggles (cmd_tog, wr_tog, ld_tog), 2-FF synchronised here.
//   ctrl -> SCK  : rd_data, stable by protocol before the SCK load edge.
//   ctrl -> tick : shadow config registers + 2-bit Gray generation counter;
//                  adj_tog / arm_tog / snap_tog toggles; wd_expired level.
//   tick -> ctrl : snapshot (stable between ack and next request), FIFO write
//                  pointer (Gray), drop counter (Gray), single status bits.
`default_nettype none
module ctrl #(
    parameter [31:0]  BUILD_ID      = 32'h0000_0000,
    parameter [31:0]  TICK_HZ       = 32'd10_000_000,
    parameter integer CTRL_HZ       = 24_000_000,
    parameter integer WDT_CYCLES    = 48_000_000,   // 2 s at 24 MHz
    parameter integer OCXO_HZ       = 10_000_000,
    parameter integer OCXO_WIN_BITS = 16,
    parameter integer LOCK_CYCLES   = 4096,
    parameter integer USE_PLL       = 0,
    parameter integer FIFO_AW       = 9
) (
    input  wire               clk,

    // SPI front end (SCK domain)
    input  wire [7:0]         spi_cmd,
    input  wire [31:0]        spi_wdata,
    input  wire               spi_cmd_tog,
    input  wire               spi_wr_tog,
    input  wire               spi_ld_tog,
    output reg  [31:0]        spi_rd_data,

    // Clock monitors
    input  wire               ocxo_div,     // OCXO / 8 square wave (OCXO domain)
    input  wire               tick_hb,      // tick-domain heartbeat
    input  wire               pll_lock,     // SB_PLL40 LOCK (async)
    output reg                tick_rst,

    // Configuration to the timebase domain
    output reg  [1:0]         cfg_gen_gray,
    output reg  [7:0]         cfg_control,   // [6:0] = CONTROL bits 6..0, [7] = CONTROL bit 8 (display_gray)
    output reg  [15:0]        cfg_pattern,
    output reg  [31:0]        cfg_phase_inc,
    output reg  [31:0]        cfg_align_preset,
    output reg  [31:0]        cfg_width,
    output reg  [31:0]        cfg_period,
    output reg  [31:0]        cfg_phase_adj,
    output reg  [63:0]        cfg_at,
    output reg                adj_tog,
    output reg                arm_tog,
    output reg                wd_expired,

    // Snapshot handshake
    output reg                snap_tog,
    output reg  [2:0]         snap_sel,
    input  wire [63:0]        snap,
    input  wire               snap_ack_tog,

    // Status from the timebase domain
    input  wire               tb_pps_seen,
    input  wire               tb_pps_recent,
    input  wire               tb_display_valid,
    input  wire [2:0]         drop_gray,

    // Event FIFO read side
    output reg  [FIFO_AW-1:0] fifo_raddr,
    input  wire [127:0]       fifo_rdata,
    input  wire [FIFO_AW:0]   wrec_gray,
    output reg  [FIFO_AW:0]   rrec_gray,

    output wire               led_oe_n
);
    // ------------------------------------------------------------------
    // Register addresses
    // ------------------------------------------------------------------
    localparam [6:0] A_ID = 7'h00, A_ABI = 7'h01, A_BUILD = 7'h02, A_STATUS = 7'h03,
                     A_CONTROL = 7'h04, A_TICK_LO = 7'h05, A_TICK_HI = 7'h06,
                     A_TICK_HZ = 7'h07, A_PPS_COUNT = 7'h08, A_PPS_TICK_LO = 7'h09,
                     A_PPS_TICK_HI = 7'h0A, A_PPS_PERIOD = 7'h0B, A_TRIG_COUNT = 7'h0C,
                     A_PATTERN = 7'h10, A_PHASE_INC = 7'h11, A_PHASE_ADJ = 7'h12,
                     A_DISPLAY_WORD = 7'h13, A_ALIGN_PRESET = 7'h14,
                     A_TO_AT_LO = 7'h18, A_TO_AT_HI = 7'h19,
                     A_TO_WIDTH = 7'h1A, A_TO_PERIOD = 7'h1B, A_FIFO_LEVEL = 7'h20,
                     A_FIFO_DATA = 7'h21, A_SCRATCH = 7'h30, A_WATCHDOG = 7'h31;
    localparam [31:0] ID_VALUE  = 32'h4743_414C;  // "GCAL"
    localparam [31:0] ABI_VALUE = 32'h0001_0002;  // 1.2: ALIGN_PRESET (0x14)

    // OCXO frequency window: count OCXO/8 rising edges over 2^W ctrl cycles.
    localparam integer OX_EXP = (OCXO_HZ / 8) / (CTRL_HZ >> OCXO_WIN_BITS);
    localparam integer OX_MIN = (OX_EXP * 3) / 4;
    localparam integer OX_MAX = (OX_EXP * 5) / 4;

    function [FIFO_AW:0] g2b(input [FIFO_AW:0] g);
        integer i;
        begin   // per-bit reduction XOR: log-depth tree, not a ripple
            for (i = 0; i <= FIFO_AW; i = i + 1) g2b[i] = ^(g >> i);
        end
    endfunction

    // ------------------------------------------------------------------
    // Power-on reset (FFs are zero after configuration)
    // ------------------------------------------------------------------
    reg [3:0] por_cnt = 4'd0;
    wire por = ~por_cnt[3];
    always @(posedge clk) if (por) por_cnt <= por_cnt + 4'd1;

    // ------------------------------------------------------------------
    // Synchronisers
    // ------------------------------------------------------------------
    reg [2:0] cmd_s, wr_s, ld_s;          // [0],[1] sync, [2] previous
    reg [2:0] ox_s, hb_s;
    reg [1:0] lock_s, ack_s, seen_s, recent_s, dv_s;
    reg [2:0] drop_s1, drop_s2, drop_prev;
    reg [FIFO_AW:0] wrec_s1, wrec_s2;
    always @(posedge clk) begin
        cmd_s    <= {cmd_s[1:0], spi_cmd_tog};
        wr_s     <= {wr_s[1:0],  spi_wr_tog};
        ld_s     <= {ld_s[1:0],  spi_ld_tog};
        ox_s     <= {ox_s[1:0],  ocxo_div};
        hb_s     <= {hb_s[1:0],  tick_hb};
        lock_s   <= {lock_s[0],  pll_lock};
        ack_s    <= {ack_s[0],   snap_ack_tog};
        seen_s   <= {seen_s[0],  tb_pps_seen};
        recent_s <= {recent_s[0], tb_pps_recent};
        dv_s     <= {dv_s[0],    tb_display_valid};
        drop_s1  <= drop_gray;   drop_s2 <= drop_s1;
        wrec_s1  <= wrec_gray;   wrec_s2 <= wrec_s1;
    end
    wire cmd_ev = cmd_s[2] ^ cmd_s[1];
    wire wr_ev  = wr_s[2]  ^ wr_s[1];
    wire ld_ev  = ld_s[2]  ^ ld_s[1];

    // ------------------------------------------------------------------
    // Clock monitors
    // ------------------------------------------------------------------
    reg [6:0]  ox_idle, hb_idle;
    reg [OCXO_WIN_BITS-1:0] ox_win;
    reg [15:0] ox_cnt;
    reg        ox_inrange;
    reg        ocxo_ok;
    reg [12:0] lock_cnt;
    reg        pll_ok;
    reg        tb_run;          // timebase released and running
    wire       ox_edge = ox_s[2] ^ ox_s[1];
    wire       ox_rise = ox_s[1] & ~ox_s[2];
    wire       hb_edge = hb_s[2] ^ hb_s[1];
    wire       ox_alive = (ox_idle < 7'd64);
    wire       hb_alive = (hb_idle < 7'd64);
    wire       lock_done = (lock_cnt == LOCK_CYCLES[12:0]);
    wire       timebase_ok = ocxo_ok && pll_ok;

    always @(posedge clk) begin
        if (por) begin
            ox_idle <= 7'h7F; hb_idle <= 7'h7F;
            ox_win <= {OCXO_WIN_BITS{1'b0}}; ox_cnt <= 16'd0; ox_inrange <= 1'b0;
            ocxo_ok <= 1'b0; lock_cnt <= 13'd0; pll_ok <= 1'b0;
            tick_rst <= 1'b1; tb_run <= 1'b0;
        end else begin
            if (ox_edge) ox_idle <= 7'd0; else if (ox_idle != 7'h7F) ox_idle <= ox_idle + 7'd1;
            if (hb_edge) hb_idle <= 7'd0; else if (hb_idle != 7'h7F) hb_idle <= hb_idle + 7'd1;

            ox_win <= ox_win + 1'b1;
            if (&ox_win) begin
                ox_inrange <= (ox_cnt >= OX_MIN[15:0]) && (ox_cnt <= OX_MAX[15:0]);
                ox_cnt     <= {15'd0, ox_rise};
            end else if (ox_rise && ox_cnt != 16'hFFFF) begin
                ox_cnt <= ox_cnt + 16'd1;
            end
            if (!ox_alive) ox_inrange <= 1'b0;
            ocxo_ok <= ox_alive && ox_inrange;

            if (!lock_s[1] || !ocxo_ok) lock_cnt <= 13'd0;
            else if (!lock_done)        lock_cnt <= lock_cnt + 13'd1;
            pll_ok <= hb_alive && (USE_PLL == 0 ? 1'b1 : lock_done);

            tick_rst <= !timebase_ok;
            tb_run   <= timebase_ok && !tick_rst;
        end
    end

    // ------------------------------------------------------------------
    // FIFO read side state
    // ------------------------------------------------------------------
    reg  [FIFO_AW+2:0] rword;                 // word read pointer
    reg  [FIFO_AW:0]   wrec_bin;
    wire [FIFO_AW+2:0] avail = {wrec_bin, 2'b00} - rword;
    wire [FIFO_AW:0]   rrec  = rword[FIFO_AW+2:2];
    reg  [FIFO_AW:0]   level;    // registered: complete records waiting

    // ------------------------------------------------------------------
    // Status / readback
    // ------------------------------------------------------------------
    reg        pps_seen;
    reg        fifo_ovf;
    reg [31:0] scratch;
    reg [31:0] tick_hi_l, ppst_hi_l;
    reg        oe_on;
    assign led_oe_n = ~oe_on;

    wire [31:0] status = {25'd0,
                          recent_s[1] & tb_run,     // 6 pps_recent
                          wd_expired,               // 5
                          dv_s[1] & tb_run,         // 4 display_valid
                          fifo_ovf,                 // 3
                          pps_seen,                 // 2
                          pll_ok,                   // 1
                          ocxo_ok};                 // 0

    reg [31:0] rd_local;
    always @* begin
        case (spi_cmd[6:0])
            A_ID:          rd_local = ID_VALUE;
            A_ABI:         rd_local = ABI_VALUE;
            A_BUILD:       rd_local = BUILD_ID;
            A_STATUS:      rd_local = status;
            A_CONTROL:     rd_local = {23'd0, cfg_control[7], 1'b0, cfg_control[6:0]};
            A_TICK_HI:     rd_local = tick_hi_l;
            A_TICK_HZ:     rd_local = TICK_HZ;
            A_PPS_TICK_HI: rd_local = ppst_hi_l;
            A_PATTERN:      rd_local = {16'd0, cfg_pattern};
            A_PHASE_INC:    rd_local = cfg_phase_inc;
            A_ALIGN_PRESET: rd_local = cfg_align_preset;
            A_TO_AT_LO:     rd_local = cfg_at[31:0];
            A_TO_AT_HI:     rd_local = cfg_at[63:32];
            A_TO_WIDTH:     rd_local = cfg_width;
            A_TO_PERIOD:    rd_local = cfg_period;
            A_FIFO_LEVEL:   rd_local = {{(31-FIFO_AW){1'b0}}, level};
            A_SCRATCH:      rd_local = scratch;
            default:        rd_local = 32'd0;
        endcase
    end

    // spi_cmd is stable for >= 1 ctrl cycle before cmd_ev, so a registered
    // copy of the mux is valid in the cmd_ev cycle (cuts the long path).
    reg [31:0] rd_local_q;
    always @(posedge clk) rd_local_q <= rd_local;

    reg        is_snap;
    reg [2:0]  snap_code;
    always @* begin
        is_snap = 1'b1; snap_code = 3'd0;
        case (spi_cmd[6:0])
            A_TICK_LO:      snap_code = 3'd0;
            A_PPS_TICK_LO:  snap_code = 3'd1;
            A_PPS_COUNT:    snap_code = 3'd2;
            A_PPS_PERIOD:   snap_code = 3'd3;
            A_TRIG_COUNT:   snap_code = 3'd4;
            A_DISPLAY_WORD: snap_code = 3'd5;
            default:        is_snap = 1'b0;
        endcase
    end

    // ------------------------------------------------------------------
    // Main control FSM
    // ------------------------------------------------------------------
    localparam [2:0] S_IDLE = 3'd0, S_SNAP = 3'd1, S_FSET = 3'd2, S_F1 = 3'd3, S_F2 = 3'd4;
    reg [2:0]  state;
    reg [6:0]  to_cnt;
    reg        f_active, f_first, cur_valid, next_valid, f_idx, f_valid;
    reg [1:0]  f_wsel;
    reg [1:0]  gen_bin;
    reg [1:0]  bump_d, adj_d, arm_d;      // request delay lines
    reg [31:0] wd_cnt;
    wire [FIFO_AW+2:0] f_addr = rword + {{(FIFO_AW+2){1'b0}}, f_idx};

    always @(posedge clk) begin
        if (por) begin
            spi_rd_data <= 32'd0;
            cfg_gen_gray <= 2'd0; gen_bin <= 2'd0;
            cfg_control <= 8'd0; cfg_pattern <= 16'd0; cfg_phase_inc <= 32'd0;
            cfg_align_preset <= 32'd0;
            cfg_width <= 32'd1; cfg_period <= 32'd0; cfg_phase_adj <= 32'd0;
            cfg_at <= 64'd0; adj_tog <= 1'b0; arm_tog <= 1'b0;
            wd_expired <= 1'b0; wd_cnt <= 32'd0;
            snap_tog <= 1'b0; snap_sel <= 3'd0;
            fifo_raddr <= {FIFO_AW{1'b0}};
            rrec_gray <= {FIFO_AW+1{1'b0}};
            rword <= {FIFO_AW+3{1'b0}}; wrec_bin <= {FIFO_AW+1{1'b0}};
            level <= {FIFO_AW+1{1'b0}};
            pps_seen <= 1'b0; fifo_ovf <= 1'b0; scratch <= 32'd0;
            tick_hi_l <= 32'd0; ppst_hi_l <= 32'd0; oe_on <= 1'b0;
            state <= S_IDLE; to_cnt <= 7'd0;
            f_active <= 1'b0; f_first <= 1'b0; cur_valid <= 1'b0; next_valid <= 1'b0;
            f_idx <= 1'b0; f_valid <= 1'b0; f_wsel <= 2'd0;
            bump_d <= 2'd0; adj_d <= 2'd0; arm_d <= 2'd0;
            drop_prev <= 3'd0;
        end else begin
            // --- delayed request strobes towards the timebase ---------
            bump_d <= {bump_d[0], 1'b0};
            adj_d  <= {adj_d[0],  1'b0};
            arm_d  <= {arm_d[0],  1'b0};
            if (bump_d[1]) begin
                gen_bin      <= gen_bin + 2'd1;
                cfg_gen_gray <= (gen_bin + 2'd1) ^ ((gen_bin + 2'd1) >> 1);
            end
            if (adj_d[1]) adj_tog <= ~adj_tog;
            if (arm_d[1]) arm_tog <= ~arm_tog;

            // --- FIFO pointers ----------------------------------------
            wrec_bin  <= g2b(wrec_s2);
            rrec_gray <= rrec ^ (rrec >> 1);
            level     <= wrec_bin - rrec - {{FIFO_AW{1'b0}}, (rword[1:0] != 2'd0)};

            // --- sticky status -----------------------------------------
            if (seen_s[1] && tb_run) pps_seen <= 1'b1;
            drop_prev <= drop_s2;
            if (drop_s2 != drop_prev && tb_run) fifo_ovf <= 1'b1;

            // --- SPI writes -------------------------------------------
            if (wr_ev && !spi_cmd[7]) begin
                case (spi_cmd[6:0])
                    A_CONTROL: begin
                        cfg_control <= {spi_wdata[8], spi_wdata[6:0]};
                        if (spi_wdata[7]) fifo_ovf <= 1'b0;
                        bump_d[0] <= 1'b1;
                    end
                    A_PATTERN:      begin cfg_pattern      <= spi_wdata[15:0]; bump_d[0] <= 1'b1; end
                    A_PHASE_INC:    begin cfg_phase_inc    <= spi_wdata;       bump_d[0] <= 1'b1; end
                    A_ALIGN_PRESET: begin cfg_align_preset <= spi_wdata;       bump_d[0] <= 1'b1; end
                    A_PHASE_ADJ:    begin cfg_phase_adj    <= spi_wdata;       adj_d[0]  <= 1'b1; end
                    A_TO_AT_LO:     cfg_at[31:0]  <= spi_wdata;
                    A_TO_AT_HI:     begin cfg_at[63:32] <= spi_wdata;          arm_d[0]  <= 1'b1; end
                    A_TO_WIDTH:     begin cfg_width     <= spi_wdata;          bump_d[0] <= 1'b1; end
                    A_TO_PERIOD:    begin cfg_period    <= spi_wdata;          bump_d[0] <= 1'b1; end
                    A_SCRATCH:      scratch <= spi_wdata;
                    default: ;
                endcase
            end

            // --- watchdog ---------------------------------------------
            if (wr_ev && !spi_cmd[7] && spi_cmd[6:0] == A_WATCHDOG) begin
                wd_cnt     <= 32'd0;
                wd_expired <= 1'b0;
            end else if (!wd_expired) begin
                if (wd_cnt == WDT_CYCLES - 1) begin
                    wd_expired     <= 1'b1;
                    cfg_control[0] <= 1'b0;   // display_enable
                    cfg_control[5] <= 1'b0;   // trig_out_enable
                    bump_d[0]      <= 1'b1;
                end else begin
                    wd_cnt <= wd_cnt + 32'd1;
                end
            end

            // --- LED output enable (registered, active low on the pin) --
            oe_on <= cfg_control[0] && !wd_expired && dv_s[1] && tb_run;

            // --- SPI reads --------------------------------------------
            case (state)
                S_IDLE: begin
                    if (cmd_ev && spi_cmd[7]) begin
                        f_active <= 1'b0;
                        if (spi_cmd[6:0] == A_FIFO_DATA) begin
                            f_active  <= 1'b1;
                            f_first   <= 1'b1;
                            cur_valid <= 1'b0;
                            f_idx     <= 1'b0;
                            state     <= S_FSET;
                        end else if (is_snap) begin
                            if (tb_run) begin
                                snap_sel <= snap_code;
                                snap_tog <= ~snap_tog;
                                to_cnt   <= 7'd0;
                                state    <= S_SNAP;
                            end else begin
                                spi_rd_data <= 32'd0;
                                if (spi_cmd[6:0] == A_TICK_LO)     tick_hi_l <= 32'd0;
                                if (spi_cmd[6:0] == A_PPS_TICK_LO) ppst_hi_l <= 32'd0;
                            end
                        end else begin
                            spi_rd_data <= rd_local_q;
                        end
                    end else if (cmd_ev) begin
                        f_active <= 1'b0;
                    end else if (ld_ev && f_active) begin
                        // the SCK domain just loaded spi_rd_data
                        if (!f_first && cur_valid) rword <= rword + 1'b1;  // pop
                        cur_valid <= next_valid;
                        f_idx     <= next_valid;
                        f_first   <= 1'b0;
                        state     <= S_FSET;
                    end
                end
                S_SNAP: begin
                    to_cnt <= to_cnt + 7'd1;
                    if (ack_s[1] == snap_tog) begin
                        spi_rd_data <= snap[31:0];
                        if (spi_cmd[6:0] == A_TICK_LO)     tick_hi_l <= snap[63:32];
                        if (spi_cmd[6:0] == A_PPS_TICK_LO) ppst_hi_l <= snap[63:32];
                        state <= S_IDLE;
                    end else if (&to_cnt || !tb_run) begin
                        spi_rd_data <= 32'd0;
                        state <= S_IDLE;
                    end
                end
                S_FSET: begin
                    fifo_raddr <= f_addr[FIFO_AW+1:2];
                    f_wsel     <= f_addr[1:0];
                    f_valid    <= tb_run && (avail > {{(FIFO_AW+2){1'b0}}, f_idx});
                    state      <= S_F1;
                end
                S_F1: state <= S_F2;           // BRAM read latency
                S_F2: begin
                    spi_rd_data <= f_valid ? fifo_rdata[32*f_wsel +: 32] : 32'd0;
                    next_valid  <= f_valid;
                    state       <= S_IDLE;
                end
                default: state <= S_IDLE;
            endcase

            // --- timebase reset clears the FIFO and pending snapshot ---
            if (tick_rst) begin
                rword     <= {FIFO_AW+3{1'b0}};
                wrec_bin  <= {FIFO_AW+1{1'b0}};
                rrec_gray <= {FIFO_AW+1{1'b0}};
                f_active  <= 1'b0;
                cur_valid <= 1'b0;
                next_valid <= 1'b0;
            end
        end
    end
endmodule
`default_nettype wire
