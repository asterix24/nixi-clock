# nixi clock

## Piattaforma

- MCU RP2040 con 2 MB di flash esterna (XIP) e 264 KB di RAM
- WiFi tramite CYW43 (`cyw43`, `cyw43-pio`)
- Firmware in Rust con Embassy (`embassy-rp`, `embassy-net`)
- Lista di credenziali WiFi definita in fase di build: `SSID`, `PASSWORD`, `SSID_FOLDBACK`, `PASSWORD_FOLDBACK`

## Bootloader

La scheda prevede un bootloader piccolo e non modificabile per programmare il fw.

Il bootloader deve:

- implementare un server tftp
- calcolare l'md5 dell'applicativo e verificarne l'integrità
- all'avvio rimanere in ascolto di un fw via tftp e validarlo in base all'header ricevuto

### Partizioni della memoria

La memoria viene ripartita nel seguente modo:

- bootloader
- header applicativo
- applicativo

### Header applicativo

L'header è lungo 24 byte:

| Campo | Dimensione |
| --- | --- |
| magic number | 4 byte |
| md5 del fw | 16 byte (128 bit) |
| lunghezza del fw | 4 byte |

### Avvio

All'avvio il bootloader prova a connettersi al WiFi usando la lista di credenziali.

- Se la connessione riesce, avvia il server tftp e passa alla validazione del fw.
- Se nessuna credenziale funziona, passa direttamente alla validazione del fw.

La validazione controlla l'header e l'md5 del fw.

- Se il fw è valido e il WiFi è connesso, parte il timeout di 2 s, poi salta all'applicativo. Una richiesta tftp ricevuta durante il timeout annulla il salto.
- Se il fw è valido e il WiFi non è connesso, salta subito all'applicativo.
- Se il fw non è valido e il WiFi è connesso, rimane in boot in attesa di un fw via tftp.
- Se il fw non è valido e il WiFi non è connesso, rimane in boot a riprovare la lista di credenziali, con un timeout di 2 s tra un tentativo e l'altro. Appena si connette, avvia il server tftp e attende un fw.

### Aggiornamento via tftp

1. Quando un client manda una richiesta, il server riceve il primo blocco del file, dove si trova l'header.
2. Se il magic number è errato, rifiuta il trasferimento e non tocca la flash.
3. Se il magic number è giusto, salva in RAM la lunghezza del fw e l'md5.
4. Cancella la partizione dell'header, così un trasferimento interrotto non lascia un header valido.
5. Scrive il fw nella partizione applicativa, a partire dal byte 24 del file.
6. A fine scrittura calcola l'md5 del fw scritto, sulla lunghezza indicata nell'header, e lo confronta con l'md5 salvato.
7. Se coincidono, scrive il nuovo header nella sua partizione e salta all'applicativo.
8. In caso contrario rimane nel boot.

L'header viene scritto per ultimo: è ciò che rende valido il fw.

## Vincoli

- La flash si cancella a settori da 4 KB e si programma a pagine da 256 byte: l'header occupa almeno un settore proprio.
- Durante cancellazione e scrittura la flash non è leggibile in XIP: il codice che le esegue deve stare in RAM.
- Il bootloader mantiene `BOOT2` all'inizio della flash.
- L'applicativo va linkato all'indirizzo della sua partizione (`memory.x` dedicato, senza `BOOT2`).
- Prima del salto il bootloader imposta VTOR e stack pointer dalla vector table dell'applicativo.
- Il bootloader deve includere WiFi e stack di rete, compresi i blob CYW43: la sua dimensione va considerata nel partizionamento.
- l'applicativo per andare in bootloader solo tramite un comando di reset
- se nessuna credenziale funziona, lo segnala con il logger attuale del firmware
- Formato del file: header di 24 byte in testa al file, seguito subito dal fw, che occupa il resto del primo blocco tftp e i blocchi successivi
- I dati tftp sono sfalsati di 24 byte rispetto alle pagine della flash: la scrittura deve passare da un buffer di pagina.
- il timeout all'avvio è di 2 s, contati da quando connessione WiFi e verifica del fw sono terminate
- Algoritmo md5
- magic numeber lungo 4byte

## Da definire

- Dimensione e indirizzo di ogni partizione
