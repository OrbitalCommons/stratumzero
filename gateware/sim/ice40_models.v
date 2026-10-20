// Behavioural simulation models of the iCE40 primitives used by top.v.
// Only for the iverilog testbenches; synthesis uses the real cells.
`timescale 1ns/1ps

module SB_HFOSC #(parameter CLKHF_DIV = "0b00") (
    input  wire CLKHFPU,
    input  wire CLKHFEN,
    output reg  CLKHF
);
    // 48 MHz / 2^div. Sim override: +define+HFOSC_PPM=<signed ppm>.
`ifdef HFOSC_PPM
    localparam real PPM = `HFOSC_PPM;
`else
    localparam real PPM = 0.0;
`endif
    localparam real BASE = (CLKHF_DIV == "0b00") ? 20.8333333 :
                           (CLKHF_DIV == "0b01") ? 41.6666667 :
                           (CLKHF_DIV == "0b10") ? 83.3333333 : 166.6666667;
    localparam real HALF = BASE / 2.0 / (1.0 + PPM * 1e-6);
    initial begin
        CLKHF = 1'b0;
        #7.0;
        forever #(HALF) CLKHF = CLKHFEN ? ~CLKHF : 1'b0;
    end
endmodule

module SB_GB_IO #(
    parameter [5:0] PIN_TYPE = 6'b000001,
    parameter       PULLUP   = 1'b0
) (
    input  wire PACKAGE_PIN,
    output wire GLOBAL_BUFFER_OUTPUT
);
    assign GLOBAL_BUFFER_OUTPUT = PACKAGE_PIN;
endmodule

// Input-only subset: PIN_TYPE[1:0] == 2'b00 registered (D_IN_0 on rising
// INPUT_CLK), 2'b01 combinational.
module SB_IO #(
    parameter [5:0] PIN_TYPE = 6'b000001,
    parameter       PULLUP   = 1'b0
) (
    input  wire PACKAGE_PIN,
    input  wire INPUT_CLK,
    input  wire CLOCK_ENABLE,
    output wire D_IN_0
);
    reg q = 1'b0;
    always @(posedge INPUT_CLK) if (CLOCK_ENABLE) q <= PACKAGE_PIN;
    assign D_IN_0 = (PIN_TYPE[1:0] == 2'b00) ? q : PACKAGE_PIN;
endmodule

// PLL: measures the reference period and produces REF * (DIVF+1) /
// ((DIVR+1) * 2^DIVQ) after 16 stable reference cycles. LOCK drops and the
// output stops when the reference has been missing for 3 periods.
module SB_PLL40_CORE #(
    parameter FEEDBACK_PATH = "SIMPLE",
    parameter [3:0] DIVR = 4'd0,
    parameter [6:0] DIVF = 7'd0,
    parameter [2:0] DIVQ = 3'd0,
    parameter [2:0] FILTER_RANGE = 3'd0
) (
    input  wire REFERENCECLK,
    output reg  PLLOUTCORE,
    output wire PLLOUTGLOBAL,
    input  wire RESETB,
    input  wire BYPASS,
    output reg  LOCK
);
    real    mult;
    real    last_t, period;
    integer good;
    assign PLLOUTGLOBAL = PLLOUTCORE;
    initial begin
        mult = (DIVF + 1.0) / ((DIVR + 1.0) * (1 << DIVQ));
        last_t = -1.0; period = 0.0; good = 0; LOCK = 1'b0; PLLOUTCORE = 1'b0;
    end
    always @(posedge REFERENCECLK) begin
        if (last_t >= 0.0) begin
            period = $realtime - last_t;
            if (good < 16) good = good + 1;
        end
        last_t = $realtime;
        if (good >= 16) LOCK = 1'b1;
    end
    // loss-of-reference detection
    always begin
        #50;
        if (LOCK && ($realtime - last_t) > 3.0 * period) begin
            LOCK = 1'b0;
            good = 0;
            last_t = -1.0;
        end
    end
    // free-running output generator (phase relation to the reference is not
    // modelled; the design treats the PLL clock as its own domain anyway)
    always begin
        if (LOCK) begin
            #(period / (2.0 * mult));
            PLLOUTCORE = ~PLLOUTCORE;
        end else begin
            PLLOUTCORE = 1'b0;
            @(posedge LOCK);
        end
    end
endmodule
