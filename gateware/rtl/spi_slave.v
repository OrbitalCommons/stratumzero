// SPI slave front end, SCK clock domain. ABI: docs/fpga-spi-abi.md (v1.0).
//
// Mode 0 (CPOL=0, CPHA=0), MSB first. MOSI is sampled on rising SCK, MISO is
// updated on falling SCK. CS high asynchronously resets the bit counters.
//
// This module only shifts bits. Everything it hands to the control domain
// (cmd, wdata) is held stable for the rest of the transaction and announced by
// a toggle (cmd_tog, wr_tog, ld_tog) that the control domain synchronises.
// rd_data comes the other way: the control domain must have it stable before
// the load edge, which the protocol guarantees (8 SCK periods of dummy byte for
// the first word, 32 SCK periods for every following burst word).
//
// Bit numbering below counts rising SCK edges since CS fell, from 1.
//   edge  8      : command byte complete           -> cmd, cmd_tog
//   edge 40      : write data complete (writes)     -> wdata, wr_tog
//   edge 16+32k  : read word k loaded into tx shift -> ld_tog   (reads)
`default_nettype none
module spi_slave (
    input  wire        sck,
    input  wire        cs_n,
    input  wire        mosi,
    output reg         miso,

    output reg  [7:0]  cmd,
    output reg         cmd_tog,
    output reg  [31:0] wdata,
    output reg         wr_tog,
    output reg         ld_tog,
    input  wire [31:0] rd_data
);
    reg  [31:0] sr;        // receive shift register
    reg  [31:0] tx;        // transmit shift register
    reg  [5:0]  n;         // rising edges seen so far (saturates at 63)
    reg  [4:0]  wb;        // bit position inside a burst read word
    reg         is_read;

    wire [7:0]  cmd_now   = {sr[6:0], mosi};
    wire        at_cmd    = (n == 6'd7);
    wire        at_wdata  = !is_read && (n == 6'd39);
    wire        at_load   = is_read && ((n == 6'd15) || (n >= 6'd16 && wb == 5'd31));

    initial begin
        cmd = 8'd0; cmd_tog = 1'b0; wdata = 32'd0; wr_tog = 1'b0; ld_tog = 1'b0;
        miso = 1'b0;
    end

    // Per-transaction state: reset whenever CS is high.
    always @(posedge sck or posedge cs_n) begin
        if (cs_n) begin
            n       <= 6'd0;
            wb      <= 5'd0;
            is_read <= 1'b0;
            tx      <= 32'd0;
            sr      <= 32'd0;
        end else begin
            sr <= {sr[30:0], mosi};
            if (n != 6'd63) n <= n + 6'd1;
            if (at_cmd) is_read <= cmd_now[7];
            if (n >= 6'd16) wb <= wb + 5'd1;
            if (at_load) tx <= rd_data;
            else         tx <= {tx[30:0], 1'b0};
        end
    end

    // Values handed to the control domain: survive CS, change only at the
    // announced edge.
    always @(posedge sck) begin
        if (!cs_n) begin
            if (at_cmd) begin
                cmd     <= cmd_now;
                cmd_tog <= ~cmd_tog;
            end
            if (at_wdata) begin
                wdata  <= {sr[30:0], mosi};
                wr_tog <= ~wr_tog;
            end
            if (at_load) ld_tog <= ~ld_tog;
        end
    end

    always @(negedge sck or posedge cs_n) begin
        if (cs_n) miso <= 1'b0;
        else      miso <= tx[31];
    end
endmodule
`default_nettype wire
