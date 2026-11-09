# nixi clock

## Piattaforma

- MCU RP2040 con 2 MB di flash esterna (XIP) e 264 KB di RAM
- WiFi tramite CYW43 (`cyw43`, `cyw43-pio`)
- Firmware in Rust con Embassy (`embassy-rp`, `embassy-net`)
- Lista di credenziali WiFi definita in fase di build: `SSID`, `PASSWORD`, `SSID_FOLDBACK`, `PASSWORD_FOLDBACK`

## Struttura delle cartelle

```text
firmware/
├── app/          applicativo (crate nixi-clock, memory.x a 0x10081000)
├── bootloader/   bootloader (crate nixi-clock-bootloader, memory.x a 0x10000000)
├── common/       codice condiviso da app e bootloader (crate nixi-common)
├── cyw43/        blob del chip WiFi, condivisi da app e bootloader
├── tools/        mkimage.py: aggiunge l'header al binario dell'app
│                 mkuf2.py: uf2 completo (bootloader + header + app)
│                 flash.py: reset dell'app e invio dell'immagine via tftp
│                 check_sync.py: verifica che mappa flash e magic siano allineati
├── Makefile      `make image`, `make flash HOST=<ip>`, `make uf2`, `make load`, `make check`
├── .cargo/       target e runner comuni
└── Agent.md
```

I crate `app` e `bootloader` sono indipendenti (ognuno con il proprio `Cargo.lock` e `target/`): si compilano con `cargo build` dentro la rispettiva cartella. Entrambi dipendono da `common/` tramite `path`.

`make image` compila l'app, ne estrae il binario e antepone l'header (magic, md5, lunghezza): il file `out/nixi-clock.img` è quello da inviare via tftp al bootloader. Il magic in `tools/mkimage.py` va tenuto allineato a `common/src/header.rs`.

`make flash HOST=<ip>` usa `tools/flash.py`: manda il comando `reset` alla shell dell'applicativo (porta 20000) e ripete la richiesta tftp ogni 300 ms finché il bootloader risponde. Un client tftp standard ritrasmette troppo lentamente per centrare la finestra di 2 s.

`make uf2` compila anche il bootloader e produce `out/nixi-clock-full.uf2`, con bootloader, header e applicativo ai rispettivi indirizzi: serve per programmare una scheda vergine dal boot ROM USB (BOOTSEL). La mappa in `tools/mkuf2.py` va tenuta allineata a `common/src/partition.rs`. `make load` lo programma con `picotool`.

`cargo run` nella cartella dell'app carica l'ELF senza header: il bootloader lo considera non valido. L'applicativo si programma con `make flash` oppure `make load`.

`make check` (eseguito a ogni build) confronta mappa flash e magic tra `common/`, linker script e tool python.

## Codice comune

Il codice usato sia dal bootloader sia dall'applicativo sta nel crate `common/` (`nixi-common`, `no_std`), incluso dai due crate come dipendenza `path`.

| Modulo | Contenuto |
| --- | --- |
| `wifi` | lista di credenziali (`SSID`, `PASSWORD`, `SSID_FOLDBACK`, `PASSWORD_FOLDBACK`), join con timeout e attesa DHCP (`connect_any`) |
| `net` | avvio del CYW43 (pin, PIO, DMA, blob) e dello stack di rete, con i task `cyw43_task` e `net_task` (`net::start`) |
| `logger` | task del logger USB |
| `panic` | panic handler: `panic-probe` in debug, reset in release |
| `partition` | mappa della flash |
| `header` | formato dell'header e magic (solo parsing e serializzazione) |

Regole:

- Restano nel bootloader: server tftp, scrittura in flash, verifica md5 (`verify.rs`), salto all'applicativo.
- Restano nell'applicativo: shell, parser, display, led.
- `common/` non deve far crescere il bootloader: le funzioni che servono a uno solo dei due (ad esempio `tcp` di `embassy-net`) non vanno abilitate lì, ma nel `Cargo.toml` di chi le usa.
- Niente workspace: `app` e `bootloader` tengono il proprio `Cargo.lock`, `target/` e profilo di build. Le versioni delle dipendenze condivise vanno tenute uguali nei tre `Cargo.toml`.
- `bind_interrupts!` resta nei due `main.rs`: `net::start` riceve i binding come parametro e `logger_task` riceve il driver USB già costruito. Così ogni binario può aggiungere i propri handler (ad esempio `DMA_CH1` per i led).
- Numero di socket e modalità di risparmio energetico del WiFi sono parametri di `net::start`, perché differiscono tra bootloader e applicativo.
- `memory.x` e tool python ripetono mappa flash e magic: `make check` li confronta con `common/`.

## Coding style

- commit in inglese
- commenti in inglese

## Bootloader

La scheda prevede un bootloader piccolo e non modificabile per programmare il fw.

Il bootloader deve:

- implementare un server tftp
- calcolare l'md5 dell'applicativo e verificarne l'integrità
- all'avvio rimanere in ascolto di un fw via tftp e validarlo in base all'header ricevuto
- rispondere al ping per tutto il tempo in cui resta in boot (feature `auto-icmp-echo-reply` di `embassy-net`)
- in release, su panic, fare un reset invece di restare bloccato

### Partizioni della memoria

La memoria viene ripartita nel seguente modo:

- bootloader
- header applicativo
- applicativo

### Header applicativo

L'header è lungo 24 byte, con i campi numerici in little-endian:

| Campo | Dimensione |
| --- | --- |
| magic number | 4 byte |
| md5 del fw | 16 byte (128 bit) |
| lunghezza del fw | 4 byte |

### Avvio

All'avvio il bootloader prova a connettersi al WiFi usando la lista di credenziali.

- Se la connessione riesce, avvia il server tftp e passa alla validazione del fw.
- Il WiFi è considerato connesso quando il join è riuscito e il DHCP ha assegnato un indirizzo (timeout 10 s sul join, 15 s sul DHCP).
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

Dopo un trasferimento fallito il bootloader rivalida il fw in flash: se è ancora valido (trasferimento rifiutato prima di toccare la flash, ad esempio per magic errato) riparte il timeout di 2 s, altrimenti rimane in attesa di un fw.

Il server accetta solo richieste di scrittura in modo `octet`; durante un trasferimento rifiuta le richieste di altri client.

L'header viene scritto per ultimo: è ciò che rende valido il fw.

## Mappa della flash

| Partizione | Indirizzo | Dimensione |
| --- | --- | --- |
| bootloader (con BOOT2) | `0x10000000` | 512 KB |
| header applicativo | `0x10080000` | 4 KB |
| applicativo | `0x10081000` | 1532 KB |

Definita in `common/src/partition.rs`, `bootloader/memory.x` e `memory.x` dell'applicativo (con `boot2-none` su `embassy-rp`): vanno tenuti allineati.

## applicativo

- comando `reset` sulla shell (porta 20000): riavvia la scheda, che passa dal bootloader
- in release, su panic, fa un reset: così la scheda torna sempre raggiungibile dal bootloader
- usa la stessa lista di credenziali WiFi del bootloader, con timeout sul join
- risponde al ping

Il sisteme di build compila il binario da poter pushare sul server tftp.

Il build compila il fw in release e calcola anche l'md5 da usare per l'header. Alla fine avrò un binario con:

- header all'inizio
- binario del firmware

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
- il timeout all'avvio è di 2 s, contati da quando la verifica del fw sono terminate
- Algoritmo md5
- magic number lungo 4 byte, campi numerici in little-endian

- valore del magic number: `0x4958494E` ("NIXI")
