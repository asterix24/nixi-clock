# nixi clock

La scheda prevede una bootloader piccolo non modificabile per programmare il fw.

Il bootloader deve:

- implementa un server tftp
- calcola il crc della applicativo e verifica l'integrita
- all'avvio rimane in ascolto di un fw via tftp e lo valida in base all'header che viene mandato

La memoria viene ripartati nel seguente modo:

- bootloader
- header applicativo
- applicativo

Nell'header dell'applicativo ci sono:

- magic number
- il crc del fw scritto
- la lunghezza del fw

Il bootloader, all'avvio controlla l'header e verifica l'integrita del fw. Se integrata passa, allora salta all'applicativo dopo un certo timeout.
Se l'ingegrità non passa allora rimane in boot.

Quando parte il bootloader rimane in ascolto il server tftp, se un client manda una richiesta, allora il server riceve i primi blocchi del file dove si trova l'header, se l'header ha il magic number giusto, il boot si salva lunghezza del fw e il crc, e poi inizia a scrivere il fw nella parte applicativa.
Quando ha finito di scrivere allora calcola il crc del fw scritto della lunghezza scritta nell'header e verifica che la scrittura sia integra e coerente al crc salvato. Se tutto torna scrive il nuovo header nella nella partizione dell'header, e salta all'applicativo.
In caso contrario rimane in nel boot.
