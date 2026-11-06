/* Layout flash (2 MB):
 *   0x10000000  bootloader (BOOT2 + codice)   512 KB
 *   0x10080000  header applicativo              4 KB (un settore)
 *   0x10081000  applicativo                  resto
 * Le costanti equivalenti sono in src/partition.rs: tenerle allineate. */
MEMORY {
    BOOT2 : ORIGIN = 0x10000000, LENGTH = 0x100
    FLASH : ORIGIN = 0x10000100, LENGTH = 512K - 0x100
    RAM   : ORIGIN = 0x20000000, LENGTH = 264K
}
