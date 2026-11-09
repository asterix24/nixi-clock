# Build the application image (header + fw) ready to be sent to the bootloader.
#   make image            -> out/nixi-clock.img
#   make flash HOST=<ip>  -> reset the application and send the image via tftp
#   make uf2              -> out/nixi-clock-full.uf2 (bootloader + header + fw)
#   make load             -> program the complete uf2 with picotool (BOOTSEL)
#   make check            -> verify that flash map and magic are aligned
OBJCOPY  ?= arm-none-eabi-objcopy
PICOTOOL ?= sudo picotool
ELF      := app/target/thumbv6m-none-eabi/release/nixi-clock
BOOT_ELF := bootloader/target/thumbv6m-none-eabi/release/nixi-clock-bootloader
OUT      := out

.PHONY: image bootloader uf2 load flash check clean

image: $(OUT)/nixi-clock.img

$(OUT)/nixi-clock.img: check FORCE
	cd app && cargo build --release
	mkdir -p $(OUT)
	$(OBJCOPY) -O binary $(ELF) $(OUT)/nixi-clock.bin
	python3 tools/mkimage.py $(OUT)/nixi-clock.bin $@

bootloader: check
	cd bootloader && cargo build --release

# Complete flash image, to program a blank board through the USB boot ROM.
uf2: $(OUT)/nixi-clock-full.uf2

$(OUT)/nixi-clock-full.uf2: $(OUT)/nixi-clock.img bootloader
	$(OBJCOPY) -O binary $(BOOT_ELF) $(OUT)/bootloader.bin
	python3 tools/mkuf2.py $(OUT)/bootloader.bin $< $@

load: uf2
	$(PICOTOOL) load -v -x $(OUT)/nixi-clock-full.uf2

flash: image
	@test -n "$(HOST)" || (echo "usage: make flash HOST=<ip>"; exit 1)
	python3 tools/flash.py $(HOST) $(OUT)/nixi-clock.img

check:
	python3 tools/check_sync.py

clean:
	rm -rf $(OUT)

FORCE:
