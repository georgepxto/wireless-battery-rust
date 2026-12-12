# Código e protocolos de terceiros

## krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0)
https://github.com/krisgfx9/Wireless-Device-Battery-Monitor

Os leitores em `src/drivers/` são portados dos drivers em C++ desse projeto, e a semântica de
`src/hid.rs` (report id, tamanhos dos reports, abertura só de feature) segue o `hid.cpp` dele.
Por isso o projeto inteiro passou a ser distribuído sob a GPL-3.0; o texto completo está em
[LICENSE](LICENSE). Cada arquivo de `src/drivers/` cita as fontes dos protocolos.
Também seguem esse projeto as ideias do cartão de histórico com gráfico e estimativa de tempo
(`src/history.rs`, `src/card.rs`), dos avisos em 20/10/5% e em 80% carregando, da pausa com o PC
ocioso e do ritmo de consultas dos receptores Razer Barracuda X e HyperX Cloud Stinger 2.

## renanleonel/windows-taskbar-battery (MIT)
https://github.com/renanleonel/windows-taskbar-battery

`src/logitech/` (HID++), `src/bluetooth.rs`, `src/xbox.rs`, `src/device.rs`, `src/widget.rs`,
`src/render.rs`, `src/notify.rs`, `src/settings.rs`, `src/playstation.rs`, `src/headsetcontrol.rs`
e o manifesto em `res/` vêm desse projeto,
com adaptações (textos em português, modo "somente um", estado "carregando sem porcentagem",
fonte de ícones do Windows 10).
Também vêm dele a leitura de Bluetooth só pela SetupAPI, a devolução de memória ao Windows entre
as leituras e os testes do leitor Logitech com um receptor HID++ simulado.

```
MIT License

Copyright (c) 2026 Renan Leonel

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## jmjp/mchose-hub-native (MIT, Copyright (c) 2026 João (jmjp))
https://github.com/jmjp/mchose-hub-native

Protocolo de bateria do MCHOSE V9 Pro usado em `src/mchose.rs`.

## ushineko/sanshoku (MIT)
https://github.com/ushineko/sanshoku/issues/36

Protocolo de bateria do receptor 2.4G da AULA F75 usado em `src/aula.rs`.
