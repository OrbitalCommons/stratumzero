// Timebase domain: everything clocked by the tick clock (OCXO, or PLL output).
//
//   * 64-bit free-running tick counter (segmented, exact every cycle)
//   * PPS / trigger-in edge capture (input sample stage 1 is the SB_IO input
//     register in top.v, stage 2 + edge detect here)
//   * PPS count, period, age (pps_recent), event records into the async FIFO
//   * display phase accumulator and LED word, registered LED outputs
//   * trigger-out scheduler, registered output
//   * responder side of the snapshot / config handshakes with the control
//     domain
//
// Reset: rst_async is asserted by the control domain (POR, OCXO lost, PLL
// unlocked). It is applied asynchronously, so outputs go to their safe value
// even when this clock has stopped, and released synchronously.
`default_nettype none
module timebase #(
    parameter integer FIFO_AW          = 9,            // log2(records)
    parameter [31:0]  PPS_RECENT_TICKS = 32'd15_000_000, // 1.5 s
    parameter integer HOLD_LSB         = 8,            // max display LSBs held at 0xFFFF waiting for PPS
    parameter integer WALK_SHIFT       = 21            // walking-one step = 2^WALK_SHIFT ticks
) (
    input  wire               clk,
    input  wire               rst_async,

    input  wire               pps_s1,       // PPS sampled by IO register
    input  wire               trig_s1,      // TRIGGER_IN sampled by IO register

    // Configuration from the control domain. All quasi-static: they change
    // only together with cfg_gen_gray / *_tog, which are synchronised here.
    input  wire [1:0]         cfg_gen_gray,
    input  wire [7:0]         cfg_control,
    input  wire [15:0]        cfg_pattern,
    input  wire [31:0]        cfg_phase_inc,
    input  wire [31:0]        cfg_align_preset,
    input  wire [31:0]        cfg_width,
    input  wire [31:0]        cfg_period,
    input  wire               wd_expired_async,
    input  wire               adj_tog_async,
    input  wire [31:0]        cfg_phase_adj,
    input  wire               arm_tog_async,
    input  wire [63:0]        cfg_at,

    // Snapshot handshake (control domain requests, we capture and ack).
    input  wire               snap_tog_async,
    input  wire [2:0]         snap_sel,
    output reg  [63:0]        snap,
    output reg                snap_ack_tog,

    // Single-bit status, synchronised by the control domain.
    output reg                st_pps_seen,
    output reg                st_pps_recent,
    output reg                st_display_valid,

    // Event FIFO write port (one 128-bit record per cycle).
    output wire               fifo_we,
    output wire [FIFO_AW-1:0] fifo_waddr,
    output wire [127:0]       fifo_wdata,
    output reg  [FIFO_AW:0]   wrec_gray,
    input  wire [FIFO_AW:0]   rrec_gray_async,
    output reg  [2:0]         drop_gray,

    output reg  [15:0]        led_bits,
    output reg                trig_out,
    output wire               heartbeat
);
    localparam [FIFO_AW:0] DEPTH = (1 << FIFO_AW);

    // ------------------------------------------------------------------
    // Reset synchroniser (async assert, sync release)
    // ------------------------------------------------------------------
    reg rst_r1 = 1'b1, rst_r2 = 1'b1;
    always @(posedge clk or posedge rst_async)
        if (rst_async) {rst_r2, rst_r1} <= 2'b11;
        else           {rst_r2, rst_r1} <= {rst_r1, 1'b0};
    wire rst = rst_r2;

    // Heartbeat for the control-domain clock monitor. No reset on purpose:
    // it shows whether this clock runs, independent of the reset state.
    reg [3:0] hb = 4'd0;
    always @(posedge clk) hb <= hb + 4'd1;
    assign heartbeat = hb[3];

    // ------------------------------------------------------------------
    // Synchronisers for control-domain signals
    // ------------------------------------------------------------------
    reg [1:0] gen_s1, gen_s2, gen_last;
    reg       wd_s1, wd_s2;
    reg       adj_s1, adj_s2, adj_last;
    reg       arm_s1, arm_s2, arm_last;
    reg       snap_s1, snap_s2;
    reg [FIFO_AW:0] rrec_s1, rrec_s2;
    always @(posedge clk or posedge rst) begin
        if (rst) begin
            gen_s1 <= 2'd0; gen_s2 <= 2'd0;
            wd_s1 <= 1'b1;  wd_s2 <= 1'b1;
            adj_s1 <= 1'b0; adj_s2 <= 1'b0;
            arm_s1 <= 1'b0; arm_s2 <= 1'b0;
            snap_s1 <= 1'b0; snap_s2 <= 1'b0;
            rrec_s1 <= {FIFO_AW+1{1'b0}}; rrec_s2 <= {FIFO_AW+1{1'b0}};
        end else begin
            gen_s1 <= cfg_gen_gray;     gen_s2 <= gen_s1;
            wd_s1  <= wd_expired_async; wd_s2  <= wd_s1;
            adj_s1 <= adj_tog_async;    adj_s2 <= adj_s1;
            arm_s1 <= arm_tog_async;    arm_s2 <= arm_s1;
            snap_s1 <= snap_tog_async;  snap_s2 <= snap_s1;
            rrec_s1 <= rrec_gray_async; rrec_s2 <= rrec_s1;
        end
    end

    // ------------------------------------------------------------------
    // Local copies of configuration
    // ------------------------------------------------------------------
    reg        cfg_init;
    reg [7:0]  ctl;
    reg [15:0] pattern;
    reg [31:0] phase_inc;
    reg [31:0] align_preset;
    reg [31:0] width;
    reg [31:0] period;
    wire       load_cfg = cfg_init || (gen_s2 != gen_last);

    always @(posedge clk or posedge rst) begin
        if (rst) begin
            cfg_init     <= 1'b1;
            gen_last     <= 2'd0;
            ctl          <= 8'd0;
            pattern      <= 16'd0;
            phase_inc    <= 32'd0;
            align_preset <= 32'd0;
            width        <= 32'd1;
            period       <= 32'd0;
        end else if (load_cfg) begin
            cfg_init     <= 1'b0;
            gen_last     <= gen_s2;
            ctl          <= cfg_control;
            pattern      <= cfg_pattern;
            phase_inc    <= cfg_phase_inc;
            align_preset <= cfg_align_preset;
            width        <= cfg_width;
            period       <= cfg_period;
        end
    end

    wire       disp_en      = ctl[0] & ~wd_s2;
    wire [1:0] disp_mode    = ctl[2:1];
    wire       trig_in_en   = ctl[3];
    wire       trig_both    = ctl[4];
    wire       trig_out_en  = ctl[5] & ~wd_s2;
    wire       pps_align    = ctl[6];
    wire       disp_gray    = ctl[7];   // time word shown in reflected Gray code

    // ------------------------------------------------------------------
    // 64-bit tick counter, four 16-bit segments with registered carry
    // look-ahead. {t3,t2,t1,t0} is the exact count every cycle.
    // ------------------------------------------------------------------
    reg [15:0] t0, t1, t2, t3;
    reg        f0, m1, m2;   // f0: t0 is 0xFFFF now; m1/m2: t1/t2 are 0xFFFF
    always @(posedge clk or posedge rst) begin
        if (rst) begin
            t0 <= 16'd0; t1 <= 16'd0; t2 <= 16'd0; t3 <= 16'd0;
            f0 <= 1'b0; m1 <= 1'b0; m2 <= 1'b0;
        end else begin
            t0 <= t0 + 16'd1;
            f0 <= (t0 == 16'hFFFE);
            m1 <= (t1 == 16'hFFFF);
            m2 <= (t2 == 16'hFFFF);
            if (f0)             t1 <= t1 + 16'd1;
            if (f0 & m1)        t2 <= t2 + 16'd1;
            if (f0 & m1 & m2)   t3 <= t3 + 16'd1;
        end
    end
    wire [63:0] tick = {t3, t2, t1, t0};

    // ------------------------------------------------------------------
    // Edge detection. Stage 1 is the IO input register, stage 2 here,
    // stage 3 holds the previous value. Edges are ignored for the first
    // cycles after reset so a high input at release is not an edge.
    // ------------------------------------------------------------------
    reg p2, p3, g2, g3;
    reg [1:0] warm;
    wire ready = warm[1];
    always @(posedge clk or posedge rst) begin
        if (rst) begin
            p2 <= 1'b0; p3 <= 1'b0; g2 <= 1'b0; g3 <= 1'b0; warm <= 2'd0;
        end else begin
            p2 <= pps_s1;  p3 <= p2;
            g2 <= trig_s1; g3 <= g2;
            if (!ready) warm <= warm + 2'd1;
        end
    end
    wire pps_ev  = ready &  p2 & ~p3;
    wire trg_r   = ready &  g2 & ~g3 & trig_in_en;
    wire trg_f   = ready & ~g2 &  g3 & trig_in_en & trig_both;
    wire trg_ev  = trg_r | trg_f;

    // ------------------------------------------------------------------
    // PPS bookkeeping
    // ------------------------------------------------------------------
    reg [63:0] pps_tick;
    reg [31:0] pps_count, pps_count_p1;   // p1 = pps_count + 1, kept incrementally
    reg [31:0] pps_period;
    reg [31:0] pps_age;                   // ticks since last PPS, saturating
    reg        age_valid;                 // at least one PPS seen (age meaningful)
    reg [23:0] pps_seq;
    reg        pps_rec_recent;
    wire [31:0] ppsc_now = pps_ev ? pps_count_p1 : pps_count;

    always @(posedge clk or posedge rst) begin
        if (rst) begin
            pps_tick      <= 64'd0;
            pps_count     <= 32'd0;
            pps_count_p1  <= 32'd1;
            pps_period    <= 32'd0;
            pps_age       <= 32'd0;
            age_valid     <= 1'b0;
            pps_seq       <= 24'd0;
            pps_rec_recent<= 1'b0;
            st_pps_seen   <= 1'b0;
            st_pps_recent <= 1'b0;
        end else begin
            if (pps_age != 32'hFFFF_FFFF) pps_age <= pps_age + 32'd1;
            st_pps_recent <= age_valid && (pps_age < PPS_RECENT_TICKS);
            if (pps_ev) begin
                pps_tick       <= tick;
                pps_seq        <= pps_count[23:0];
                pps_count      <= pps_count_p1;
                pps_count_p1   <= pps_count_p1 + 32'd1;
                pps_period     <= age_valid ? pps_age : 32'd0;
                pps_age        <= 32'd1;
                age_valid      <= 1'b1;
                pps_rec_recent <= st_pps_recent;
                st_pps_seen    <= 1'b1;
            end
        end
    end

    // ------------------------------------------------------------------
    // Trigger-out scheduler
    //   Arm: cfg_at copied, AT-2 computed over two cycles, compare enabled
    //   after it settles. Segment equality is registered, so the start
    //   decision is made in the cycle where tick == AT-1 and the output
    //   register rises on the edge where tick becomes AT.
    // ------------------------------------------------------------------
    reg [63:0] at_q;
    reg [31:0] atm_lo, atm_hi;
    reg        atm_b;
    reg [3:0]  seg_eq;
    reg        armed;
    reg [2:0]  arm_settle;
    reg        prun, pz;
    reg [31:0] pc;
    reg [31:0] wc;
    reg        wz;
    reg        tout_ev;          // registered: pulse started at previous edge
    reg [31:0] trig_count;

    wire [31:0] width_m1   = (width == 32'd0) ? 32'd0 : width - 32'd1;
    wire        width_le1  = (width[31:1] == 31'd0);
    wire [31:0] period_m1  = period - 32'd1;
    wire        period_le1 = (period[31:1] == 31'd0);   // 0 handled by one-shot
    wire        hit        = armed && (arm_settle == 3'd0) && (&seg_eq);
    wire        pstart     = prun && pz;
    wire        start      = hit || pstart;

    always @(posedge clk or posedge rst) begin
        if (rst) begin
            at_q <= 64'd0; atm_lo <= 32'd0; atm_hi <= 32'd0; atm_b <= 1'b0;
            seg_eq <= 4'd0; armed <= 1'b0; arm_settle <= 3'd0;
            prun <= 1'b0; pz <= 1'b0; pc <= 32'd0;
            wc <= 32'd0; wz <= 1'b0; trig_out <= 1'b0; tout_ev <= 1'b0;
            arm_last <= 1'b0;
        end else begin
            // AT-2, two-stage subtract (lo then hi with registered borrow)
            {atm_b, atm_lo} <= {1'b0, at_q[31:0]} - 33'd2;
            atm_hi          <= at_q[63:32] - {31'd0, atm_b};
            seg_eq[0] <= (t0 == atm_lo[15:0]);
            seg_eq[1] <= (t1 == atm_lo[31:16]);
            seg_eq[2] <= (t2 == atm_hi[15:0]);
            seg_eq[3] <= (t3 == atm_hi[31:16]);
            if (arm_settle != 3'd0) arm_settle <= arm_settle - 3'd1;

            tout_ev <= 1'b0;

            // period counter
            pc <= pc - 32'd1;
            pz <= (pc == 32'd1);

            // width counter / pulse end
            if (trig_out) begin
                if (wz) trig_out <= 1'b0;
                else begin
                    wc <= wc - 32'd1;
                    wz <= (wc == 32'd1);
                end
            end

            if (start) begin
                armed <= 1'b0;
                prun  <= (period != 32'd0);
                pc    <= period_m1;
                pz    <= period_le1;
                if (trig_out_en) begin
                    trig_out <= 1'b1;
                    tout_ev  <= 1'b1;
                    wc       <= width_m1;
                    wz       <= width_le1;
                end
            end

            if (arm_s2 != arm_last) begin
                arm_last   <= arm_s2;
                at_q       <= cfg_at;
                armed      <= 1'b1;
                arm_settle <= 3'd5;
                prun       <= 1'b0;
            end

            if (!trig_out_en) begin
                armed    <= 1'b0;
                prun     <= 1'b0;
                trig_out <= 1'b0;
                tout_ev  <= 1'b0;
            end
        end
    end

    // ------------------------------------------------------------------
    // Event records and FIFO write side
    //   Priority when several records are pending in one cycle:
    //   PPS > trigger-in > trigger-out. Each source has one pending slot.
    // ------------------------------------------------------------------
    reg        pps_pend;
    reg        trg_pend;  reg [3:0] trg_type; reg [63:0] trg_tick;
    reg [31:0] trg_ppsc;  reg [23:0] trg_seq;  reg trg_recent;
    reg        tout_pend; reg [63:0] tout_tick;
    reg [31:0] tout_ppsc; reg [23:0] tout_seq; reg tout_recent;
    reg [23:0] seq_r, seq_f, seq_o;
    reg        ovf_before;
    reg [2:0]  drop_bin;
    reg [FIFO_AW:0] wrec;
    reg [FIFO_AW:0] rrec_bin;

    function [FIFO_AW:0] g2b(input [FIFO_AW:0] g);
        integer i;
        begin   // per-bit reduction XOR: log-depth tree, not a ripple
            for (i = 0; i <= FIFO_AW; i = i + 1) g2b[i] = ^(g >> i);
        end
    endfunction

    wire [FIFO_AW:0] used = wrec - rrec_bin;
    wire full    = (used == DEPTH);
    wire w_pps   = pps_pend;
    wire w_trg   = !pps_pend && trg_pend;
    wire w_tout  = !pps_pend && !trg_pend && tout_pend;
    wire w_any   = pps_pend || trg_pend || tout_pend;
    wire do_write = w_any && !full;
    wire drop_full = w_any && full;
    wire drop_trg  = trg_ev && trg_pend && !w_trg;
    wire drop_tout = tout_ev && tout_pend && !w_tout;
    wire drop_any  = drop_full || drop_trg || drop_tout;

    reg [3:0]  r_type; reg [23:0] r_seq; reg r_recent;
    reg [63:0] r_tick; reg [31:0] r_ppsc;
    always @* begin
        if (w_pps) begin
            r_type = 4'd1; r_seq = pps_seq; r_recent = pps_rec_recent;
            r_tick = pps_tick; r_ppsc = pps_count;
        end else if (w_trg) begin
            r_type = trg_type; r_seq = trg_seq; r_recent = trg_recent;
            r_tick = trg_tick; r_ppsc = trg_ppsc;
        end else begin
            r_type = 4'd4; r_seq = tout_seq; r_recent = tout_recent;
            r_tick = tout_tick; r_ppsc = tout_ppsc;
        end
    end
    assign fifo_we    = do_write;
    assign fifo_waddr = wrec[FIFO_AW-1:0];
    assign fifo_wdata = {r_ppsc, r_tick[63:32], r_tick[31:0],
                         r_type, 2'b00, r_recent, ovf_before, r_seq};

    always @(posedge clk or posedge rst) begin
        if (rst) begin
            pps_pend <= 1'b0;
            trg_pend <= 1'b0; trg_type <= 4'd0; trg_tick <= 64'd0;
            trg_ppsc <= 32'd0; trg_seq <= 24'd0; trg_recent <= 1'b0;
            tout_pend <= 1'b0; tout_tick <= 64'd0;
            tout_ppsc <= 32'd0; tout_seq <= 24'd0; tout_recent <= 1'b0;
            seq_r <= 24'd0; seq_f <= 24'd0; seq_o <= 24'd0;
            ovf_before <= 1'b0;
            wrec <= {FIFO_AW+1{1'b0}};
            wrec_gray <= {FIFO_AW+1{1'b0}};
            rrec_bin <= {FIFO_AW+1{1'b0}};
            drop_gray <= 3'd0;
            drop_bin  <= 3'd0;
            trig_count <= 32'd0;
        end else begin
            rrec_bin <= g2b(rrec_s2);

            // drain one record
            if (w_pps)  pps_pend  <= 1'b0;
            if (w_trg)  trg_pend  <= 1'b0;
            if (w_tout) tout_pend <= 1'b0;
            if (do_write) begin
                wrec       <= wrec + 1'b1;
                wrec_gray  <= (wrec + 1'b1) ^ ((wrec + 1'b1) >> 1);
                ovf_before <= 1'b0;
            end
            if (drop_any) begin
                ovf_before <= 1'b1;
                drop_bin   <= drop_bin + 3'd1;
                drop_gray  <= (drop_bin + 3'd1) ^ ((drop_bin + 3'd1) >> 1);
            end

            // new events
            if (pps_ev) pps_pend <= 1'b1;
            if (trg_ev) begin
                trig_count <= trig_count + 32'd1;
                if (trg_r) seq_r <= seq_r + 24'd1;
                else       seq_f <= seq_f + 24'd1;
                if (!trg_pend || w_trg) begin
                    trg_pend   <= 1'b1;
                    trg_type   <= trg_r ? 4'd2 : 4'd3;
                    trg_seq    <= trg_r ? seq_r : seq_f;
                    trg_tick   <= tick;
                    trg_ppsc   <= ppsc_now;
                    trg_recent <= st_pps_recent;
                end
            end
            if (tout_ev) begin
                seq_o <= seq_o + 24'd1;
                if (!tout_pend || w_tout) begin
                    tout_pend   <= 1'b1;
                    tout_seq    <= seq_o;
                    tout_tick   <= tick;
                    tout_ppsc   <= ppsc_now;
                    tout_recent <= st_pps_recent;
                end
            end
        end
    end

    // ------------------------------------------------------------------
    // Display phase accumulator
    //   acc = {acc_hi[15:0], acc_lo[31:0]} (48 bits). The 32-bit low part
    //   adds PHASE_INC every tick; its carry is registered into acc_hi, so
    //   the displayed word (acc_hi) follows the ideal accumulator by exactly
    //   one tick. PHASE_ADJ adds adj[15:0] to acc[31:16] and adj[31:16]
    //   (plus that carry) to acc_hi one tick later, keeping the same skew.
    //   With pps_align the accumulator is zeroed on each PPS edge, and a
    //   wrap past 0xFFFF is held off for up to HOLD_LSB LSBs waiting for
    //   the PPS so an early wrap cannot show a false second.
    // ------------------------------------------------------------------
    reg [31:0] acc_lo;
    reg [15:0] acc_hi;
    reg        acc_cy;
    reg        adj_pend;           // stage 1: inc_eff prepared
    reg        adj_go;             // stage 2: inc_eff used this cycle
    reg [31:0] inc_adj;
    reg        adj_c;
    reg [15:0] adj_hi, adj_hi_d;
    reg [7:0]  hold_cnt;
    reg        aligned;
    reg        disp_valid_t;

    wire [31:0] inc_eff = adj_go ? inc_adj : phase_inc;
    wire [32:0] lo_sum  = {1'b0, acc_lo} + {1'b0, inc_eff};
    // When align_preset != 0, the rollover 0xFFFF -> 0x0000 intentionally occurs
    // slightly before the PPS pin edge so the optical transition lands on UTC;
    // bypass the 0xFFFF early-wrap hold in that case.
    wire        hold_en = pps_align && (align_preset == 32'd0);
    wire        holding = hold_en && (acc_hi == 16'hFFFF) && acc_cy &&
                          (hold_cnt != HOLD_LSB[7:0]) && (adj_hi_d == 16'd0);

    always @(posedge clk or posedge rst) begin
        if (rst) begin
            acc_lo <= 32'd0; acc_hi <= 16'd0; acc_cy <= 1'b0;
            adj_pend <= 1'b0; adj_go <= 1'b0; inc_adj <= 32'd0; adj_c <= 1'b0;
            adj_hi <= 16'd0; adj_hi_d <= 16'd0;
            hold_cnt <= 8'd0; aligned <= 1'b0; adj_last <= 1'b0;
        end else begin
            // PHASE_ADJ pipeline
            adj_go   <= 1'b0;
            adj_hi_d <= 16'd0;
            if (adj_s2 != adj_last) begin
                adj_last <= adj_s2;
                adj_pend <= 1'b1;
                // carry of the low-part sum belongs to acc_hi as well
                {adj_c, inc_adj} <= {1'b0, phase_inc} + {1'b0, cfg_phase_adj[15:0], 16'd0};
                adj_hi   <= cfg_phase_adj[31:16];
            end
            if (adj_pend) begin
                adj_pend <= 1'b0;
                adj_go   <= 1'b1;
            end
            if (adj_go) adj_hi_d <= adj_hi + {15'd0, adj_c};

            {acc_cy, acc_lo} <= lo_sum;
            if (holding) begin
                hold_cnt <= hold_cnt + 8'd1;          // acc_hi stays 0xFFFF
            end else if (hold_en && acc_hi == 16'hFFFF && acc_cy && adj_hi_d == 16'd0) begin
                acc_hi   <= {8'd0, hold_cnt};           // hold expired: catch up
                hold_cnt <= 8'd0;
            end else begin
                acc_hi   <= acc_hi + {15'd0, acc_cy} + adj_hi_d;
            end
            if (acc_hi != 16'hFFFF) hold_cnt <= 8'd0;

            if (pps_ev && pps_align) begin
                acc_lo   <= align_preset;
                acc_hi   <= 16'd0;
                acc_cy   <= 1'b0;
                hold_cnt <= 8'd0;
                adj_pend <= 1'b0;
                adj_go   <= 1'b0;
                adj_hi_d <= 16'd0;
                aligned  <= 1'b1;
            end
            if (disp_mode != 2'd1 || !pps_align || phase_inc == 32'd0)
                aligned <= 1'b0;
        end
    end

    // display_valid (tick-domain view) and the LED register
    always @* begin
        case (disp_mode)
            2'd0: disp_valid_t = 1'b0;
            2'd1: disp_valid_t = (phase_inc != 32'd0) && st_pps_recent &&
                                 (!pps_align || aligned);
            default: disp_valid_t = 1'b1;
        endcase
    end

    wire [3:0]  walk_pos = tick[WALK_SHIFT+3:WALK_SHIFT];
    reg  [15:0] word;
    always @* begin
        case (disp_mode)
            // Gray: g = b ^ (b >> 1). One LED changes per step, and the wrap at the
            // second (0x8000 -> 0x0000) is a single-bit change too.
            2'd1:    word = disp_gray ? (acc_hi ^ {1'b0, acc_hi[15:1]}) : acc_hi;
            2'd2:    word = pattern;
            2'd3:    word = 16'h8000 >> walk_pos;
            default: word = 16'd0;
        endcase
    end

    always @(posedge clk or posedge rst) begin
        if (rst) begin
            led_bits         <= 16'd0;
            st_display_valid <= 1'b0;
        end else begin
            st_display_valid <= disp_valid_t;
            led_bits         <= (disp_en && disp_valid_t) ? word : 16'd0;
        end
    end

    // ------------------------------------------------------------------
    // Snapshot responder
    // ------------------------------------------------------------------
    always @(posedge clk or posedge rst) begin
        if (rst) begin
            snap         <= 64'd0;
            snap_ack_tog <= 1'b0;
        end else if (snap_s2 != snap_ack_tog) begin
            snap_ack_tog <= snap_s2;
            case (snap_sel)
                3'd0: snap <= tick;
                3'd1: snap <= pps_tick;
                3'd2: snap <= {32'd0, pps_count};
                3'd3: snap <= {32'd0, pps_period};
                3'd4: snap <= {32'd0, trig_count};
                3'd5: snap <= {48'd0, led_bits};
                default: snap <= 64'd0;
            endcase
        end
    end
endmodule
`default_nettype wire
