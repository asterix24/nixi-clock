MEMORY {
    /* BOOT2 lives in the bootloader. The app starts after bootloader (512K) and header (4K):
       keep in sync with bootloader/src/partition.rs */
    /* Required by link-rp.x but empty (boot2-none): the real BOOT2 is in the bootloader */
    BOOT2 : ORIGIN = 0x10080F00, LENGTH = 0x100
    FLASH : ORIGIN = 0x10081000, LENGTH = 2048K - 512K - 4K

    /* Pick one of the two options for RAM layout     */

    /* OPTION A: Use all RAM banks as one big block   */
    /* Reasonable, unless you are doing something     */
    /* really particular with DMA or other concurrent */
    /* access that would benefit from striping        */
    RAM   : ORIGIN = 0x20000000, LENGTH = 264K

    /* OPTION B: Keep the unstriped sections separate */
    /* RAM: ORIGIN = 0x20000000, LENGTH = 256K        */
    /* SCRATCH_A: ORIGIN = 0x20040000, LENGTH = 4K    */
    /* SCRATCH_B: ORIGIN = 0x20041000, LENGTH = 4K    */
}
