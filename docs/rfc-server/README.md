# RFC-Server: Einrichtung auf dem SAP-System

Diese Anleitung beschreibt, was auf dem SAP-System (Backend und Gateway) eingerichtet
werden muss, damit der Rust-Server aus `src/server.rs` Aufrufe vom Backend annehmen kann.
Die Platzhalter in spitzen Klammern musst du durch die Werte deiner Umgebung ersetzen.

| Platzhalter | Bedeutung | Beispiel im Test |
|---|---|---|
| `<PROGRAM_ID>` | Name des registrierten Programms (`RFC_PROGRAM_ID`) | `PJL001` |
| `<GWHOST>` | Host des Gateways (`GWHOST`) | Application-Server des Systems |
| `<GWSERV>` | Gateway-Dienst (`GWSERV`), meist `sapgw<Systemnummer>` | `sapgw00` |
| `<RECHNER-IP>` | IP-Adresse des Rechners, auf dem der Rust-Server läuft | `10.10.201.24` |

## Überblick

Der Ablauf ist:

1. Der Rust-Server meldet sich unter `<PROGRAM_ID>` am Gateway an.
2. Das Gateway prüft, ob dieses Programm von diesem Host aus angemeldet werden darf (Reginfo).
3. Das Backend ruft `ZRFC_SERVER_ECHO` über eine Destination vom Typ T auf.
4. Das Gateway leitet den Aufruf an den angemeldeten Rust-Server weiter.

Der Funktionsbaustein muss im Backend existieren, damit ABAP die Schnittstelle kennt.
Sein Code wird beim Aufruf über den externen Server nicht ausgeführt.

## 1. Funktionsbaustein `ZRFC_SERVER_ECHO` (SE37)

- Funktionsgruppe: frei wählbar.
- Verarbeitungsart: **Remote-Enabled-Modul**.
- Importparameter `IV_TEXT` vom Typ `CHAR10`.
- Exportparameter `EV_TEXT` vom Typ `CHAR10`.
- Exception `EMPTY_TEXT`.

Der Quelltext ist für den Test nur zur Vollständigkeit gedacht:

```abap
FUNCTION zrfc_server_echo.
  IF iv_text IS INITIAL.
    RAISE empty_text.
  ENDIF.
  ev_text = iv_text.
ENDFUNCTION.
```

Die Schnittstelle muss mit der Rust-Seite übereinstimmen. Der Rust-Server deklariert
dieselben Parameter und die Exception `EMPTY_TEXT` (siehe `tests/server.rs`). Ändert sich
eine Seite, muss die andere mit.

## 2. Gateway-Freigabe (Reginfo)

Das Gateway erlaubt die Anmeldung eines Programms nur, wenn ein passender Eintrag in der
Reginfo-Datei steht. Die Datei liegt auf dem Gateway-Host und wird über den Parameter
`gw/reg_info` festgelegt. Gepflegt wird sie in SMGW über die Reginfo-Pflege oder direkt
in der Datei.

Eintrag-Format:

```
P TP=<PROGRAM_ID> HOST=<RECHNER-IP> ACCESS=* CANCEL=*
```

Wichtig:

- Die Datei muss konsistent sein. Im Test war die Datei zunächst fehlerhaft, danach
  wurde die Registrierung trotz korrektem Eintrag abgelehnt. Nach einer Änderung deshalb
  die Gateway-Konfiguration neu laden und die Registrierung erneut prüfen.
- `HOST` muss die Adresse sein, die das Gateway tatsächlich sieht. Das steht im
  Gateway-Trace (SMGW, Trace-Einträge zum Programm) und nicht zwingend in der IP des
  Rechners, wenn NAT oder Proxies im Spiel sind.
- Wildcards (`TP=*`, `HOST=10.10.*.*`) sind für den Test praktisch, öffnen aber jedem
  Programm aus dem Netz die Anmeldung. Für den Betrieb nur den konkreten Programmnamen und
  den konkreten Rechner eintragen.
- Zusätzlich kann `gw/sec_info` eine Prüfung auf Gateway-Ebene erzwingen. Ob das bei euch
  aktiv ist, prüft der Basis-Admin.

Typische Fehlermeldung bei fehlender Freigabe:

```
ERROR  registration of tp <PROGRAM_ID> from host <RECHNER-IP> not allowed
RC     720
```

Dann passt der Reginfo-Eintrag nicht zu Programm, Host oder Datei.

## 3. RFC-Destination (SM59)

- Verbindungstyp: **T** (Start of a registered server program).
- Programm-ID: `<PROGRAM_ID>`, exakt so wie im Reginfo-Eintrag.
- Gateway-Host: `<GWHOST>`.
- Gateway-Service: `<GWSERV>`.
- Name der Destination: `ZRFC_SERVER`, oder einen anderen Namen, den du dann im Report angibst.

## 4. Testreport `ZRFC_SERVER_CALL` (SE38)

Der Report ruft `ZRFC_SERVER_ECHO` über die Destination auf und gibt das Ergebnis aus.

- Parameter `p_dest`: Name der Destination aus Schritt 3.
- Parameter `p_text`: Text, der zurückkommen soll, `CHAR10`.
- `lv_msg` ist `CHAR80`, damit die Fehlermeldung vollständig angezeigt wird.

Erwartete Ausgaben:

| Ergebnis | Ausgabe |
|---|---|
| Erfolg | `Antwort: <Text>` |
| Kommunikationsfehler (Gateway, Netz) | `Kommunikationsfehler: <Meldung>` |
| Fehler im Rust-Server | `System-Fehler: <Meldung>` |
| Leerer Text | `Exception EMPTY_TEXT ausgelöst` |

## 5. Vorgehen beim Test

Auf der Rust-Seite:

```
set RFC_PROGRAM_ID=<PROGRAM_ID>
set GWHOST=<GWHOST>
set GWSERV=<GWSERV>
set RFC_WAIT_SECS=600
set RFC_INI=<Verzeichnis mit sapnwrfc.ini>
cargo test --test server -- --ignored --nocapture
```

Der Test meldet den Server an und wartet bis zu `RFC_WAIT_SECS` Sekunden auf einen Aufruf.
Erst danach den Report `ZRFC_SERVER_CALL` in SAP starten. Bei Erfolg steht in der
Konsole `Aufruf empfangen: <Text>`, und der Test endet mit `ok`.

## 6. Aufräumen

Nach dem Test:

- Den Reginfo-Eintrag auf den konkreten Host und Programmnamen einschränken oder entfernen,
  wenn er nicht mehr gebraucht wird.
- Der Funktionsbaustein und die Destination können bestehen bleiben. Sie sind für weitere
  Tests nützlich.

## Verantwortlichkeiten

- **Basis-Admin:** Gateway-Konfiguration, Reginfo-Datei, Parameter `gw/reg_info` und
  `gw/sec_info`, Gateway-Trace.
- **ABAP-Entwicklung:** Funktionsbaustein `ZRFC_SERVER_ECHO`, Destination in SM59, Report.
- **Rust-Seite:** Programmname, Verbindungsparameter und Testlauf.
