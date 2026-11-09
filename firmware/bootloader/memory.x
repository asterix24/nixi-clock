/* Flash layout (2 MB):
 *   0x10000000  bootloader (BOOT2 + code)   512 KB
 *   0x10080000  application header             4 KB (one sector)
 *   0x10081000  application                 rest
 * Equivalent constants are in ../common/src/partition.rs: keep them in sync. */
MEMORY {
    BOOT2 : ORIGIN = 0x10000000, LENGTH = 0x100
    FLASH : ORIGIN = 0x10000100, LENGTH = 512K - 0x100
    RAM   : ORIGIN = 0x20000000, LENGTH = 264K
}
