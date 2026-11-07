# Build the application image (header + fw) ready to be sent to the bootloader.
#   make image            -> out/nixi-clock.img
#   make flash HOST=<ip>  -> send the image via tftp
OBJCOPY ?= arm-none-eabi-objcopy
ELF     := app/target/thumbv6m-none-eabi/release/nixi-clock
OUT     := out

.PHONY: image bootloader flash clean

image: $(OUT)/nixi-clock.img

$(OUT)/nixi-clock.img: FORCE
	cd app && cargo build --release
	mkdir -p $(OUT)
	$(OBJCOPY) -O binary $(ELF) $(OUT)/nixi-clock.bin
	python3 tools/mkimage.py $(OUT)/nixi-clock.bin $@

bootloader:
	cd bootloader && cargo build --release

flash: image
	@test -n "$(HOST)" || (echo "usage: make flash HOST=<ip>"; exit 1)
	cd $(OUT) && tftp -m binary $(HOST) -c put nixi-clock.img

clean:
	rm -rf $(OUT)

FORCE:
