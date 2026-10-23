# StratumZero gateware: iCE40UP5K-SG48
#
#   make test      run all self-checking iverilog testbenches
#   make synth     yosys synth_ice40          -> build/top.json
#   make pnr       nextpnr-ice40 (PCF + clock constraints) -> build/top.asc
#   make timing    per-clock Fmax + utilisation (nextpnr report) and icetime
#   make bin       icepack                     -> build/top.bin   (default)
#   make lint      verilator --lint-only
#   make clean
#   make BUILD=build-bench INTERNAL_TICK=1   bench image, no OCXO -> build-bench/top.bin
#
# BUILD_ID defaults to the git short hash (8 hex digits = 32 bits); override
# with e.g. `make BUILD_ID=0x1234abcd`. Tools are taken from PATH, with the
# YosysHQ oss-cad-suite in ~/.local/oss-cad-suite/bin preferred if present.

OSS_CAD ?= $(HOME)/.local/oss-cad-suite/bin
export PATH := $(OSS_CAD):$(PATH)

YOSYS    ?= yosys
NEXTPNR  ?= nextpnr-ice40
ICEPACK  ?= icepack
ICETIME  ?= icetime
IVERILOG ?= iverilog
VVP      ?= vvp
VERILATOR ?= verilator

BUILD    := build
BOARD_PCF ?= ../boards/stratumzero/docs/integration/calibrator.pcf
TIMING_PCF := constraints/timing.pcf
SEED     ?= 1
# Bench: 1 = timebase from HFOSC/2 (24 MHz) for boards without the OCXO. Use BUILD=build-bench.
INTERNAL_TICK ?= 0

BUILD_ID ?= 0x$(shell git rev-parse --short=8 HEAD 2>/dev/null || echo 00000000)
BUILD_ID_HEX = $(patsubst 0x%,%,$(BUILD_ID))

RTL := rtl/spi_slave.v rtl/ctrl.v rtl/timebase.v rtl/event_ram.v rtl/top.v
SIM_MODELS := sim/ice40_models.v
TBS := tb_regs tb_capture tb_display tb_trigout tb_safety tb_pll

.PHONY: all bin synth pnr timing test lint clean
.SECONDARY:
all: bin

# ---------------------------------------------------------------- build ---
$(BUILD):
	mkdir -p $(BUILD) $(BUILD)/sim

$(BUILD)/top.json: $(RTL) | $(BUILD)
	$(YOSYS) -q -l $(BUILD)/yosys.log -p "read_verilog $(RTL); \
		chparam -set BUILD_ID 32'h$(BUILD_ID_HEX) -set INTERNAL_TICK $(INTERNAL_TICK) top; \
		synth_ice40 -top top -json $@"
	@echo "BUILD_ID = 0x$(BUILD_ID_HEX)" > $(BUILD)/build_id.txt

$(BUILD)/top.pcf: $(BOARD_PCF) $(TIMING_PCF) | $(BUILD)
	cat $(BOARD_PCF) $(TIMING_PCF) > $@

$(BUILD)/top.asc: $(BUILD)/top.json $(BUILD)/top.pcf
	$(NEXTPNR) --up5k --package sg48 --json $(BUILD)/top.json \
		--pcf $(BUILD)/top.pcf --asc $@ --report $(BUILD)/report.json \
		--seed $(SEED) -l $(BUILD)/nextpnr.log -q

$(BUILD)/top.bin: $(BUILD)/top.asc
	$(ICEPACK) $< $@
	@ls -l $@

synth: $(BUILD)/top.json
pnr:   $(BUILD)/top.asc
bin:   $(BUILD)/top.bin timing

timing: $(BUILD)/top.asc
	@python3 scripts/report.py $(BUILD)/report.json $(BUILD)/yosys.log
	@$(ICETIME) -d up5k -P sg48 -p $(BUILD)/top.pcf -t -r $(BUILD)/icetime.rpt $(BUILD)/top.asc \
		2>/dev/null | grep -E "Timing estimate" || true
	@echo "(icetime reports one global worst path across all clock domains; the"
	@echo " per-clock nextpnr numbers above are the ones that matter)"

# ----------------------------------------------------------------- test ---
$(BUILD)/sim/%.vvp: tb/%.v tb/tb_common.vh $(RTL) $(SIM_MODELS) | $(BUILD)
	$(IVERILOG) -g2005 -Itb -o $@ $< $(RTL) $(SIM_MODELS)

$(BUILD)/sim/%.log: $(BUILD)/sim/%.vvp
	$(VVP) -n $< > $@ 2>&1 || true
	@grep -E 'FAIL|PASSED|FAILED' $@ | sed 's/^/  [$*] /'

test: $(addprefix $(BUILD)/sim/,$(addsuffix .log,$(TBS)))
	@fail=0; for t in $(TBS); do \
		if grep -q 'ALL TESTS PASSED' $(BUILD)/sim/$$t.log; then echo "PASS  $$t: $$(grep 'ALL TESTS PASSED' $(BUILD)/sim/$$t.log)"; \
		else echo "FAIL  $$t (see $(BUILD)/sim/$$t.log)"; fail=1; fi; \
	done; \
	if [ $$fail -ne 0 ]; then rm -f $(BUILD)/sim/*.log; exit 1; fi

# Waived: PROCASSINIT (power-up values are relied on: iCE40 FFs are 0 after
# configuration), SYNCASYNCNET (FSPI_CS and tick_rst are intentionally async
# resets of one domain and synchronised inputs of another), TIMESCALEMOD
# (sim models only), PINMISSING (unused PLL/IO pins).
lint:
	$(VERILATOR) --lint-only -Wall -Wno-DECLFILENAME -Wno-UNUSEDSIGNAL \
		-Wno-UNUSEDPARAM -Wno-PINCONNECTEMPTY -Wno-PINMISSING -Wno-TIMESCALEMOD \
		-Wno-PROCASSINIT -Wno-SYNCASYNCNET -Wno-SIMILARNAME --top-module top \
		$(RTL) $(SIM_MODELS)

clean:
	rm -rf $(BUILD)
