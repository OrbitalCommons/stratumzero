// Dual-clock simple dual-port RAM for event records (infers SB_RAM40_4K).
// One 128-bit record per address; written in the timebase domain, read in the
// control domain. Pointer handling (Gray-coded, record granular) lives in
// timebase.v (write side) and ctrl.v (read side).
`default_nettype none
module event_ram #(
    parameter integer AW = 9,
    parameter integer DW = 128
) (
    input  wire          wclk,
    input  wire          we,
    input  wire [AW-1:0] waddr,
    input  wire [DW-1:0] wdata,
    input  wire          rclk,
    input  wire [AW-1:0] raddr,
    output reg  [DW-1:0] rdata
);
    reg [DW-1:0] mem [0:(1<<AW)-1];
    always @(posedge wclk) if (we) mem[waddr] <= wdata;
    always @(posedge rclk) rdata <= mem[raddr];
endmodule
`default_nettype wire
