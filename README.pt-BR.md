<p align="center">
  <img src="docs/icon.png" alt="O ícone do rvt: um mouse branco sobre um quadrado azul" width="96">
</p>

# rvt

[English](README.md) | **Português (Brasil)**

Configurações para mouses Rapoo da linha VT no Windows, em janela ou em linha de comando. Sem precisar do aplicativo do fabricante.

O rvt configura mouses gamer Rapoo da linha VT no Windows, sem o aplicativo do fabricante ("A HUB"): DPI, taxa de polling, sensor, botões, macros, perfis, energia e backups. É um programa de código aberto, sem conta, sem telemetria e sem código de rede; ele só conversa com o mouse pelo USB. Projeto não oficial, sem vínculo com a Rapoo.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/dpi-dark.png">
    <img src="docs/screenshots/dpi-light.png" alt="A página de DPI da janela do rvt: o estágio ativo, 3200 DPI, e os sete estágios com seus controles deslizantes" width="760">
  </picture>
</p>

A janela acima está no modo de demonstração, com um mouse simulado.

**Baixar:** [release mais recente](https://github.com/matheusgomes062/rvt/releases/latest) (Windows 10 ou 11, 64 bits, sem instalador).<br>
**Testado em:** um VT7 MAX pelo receptor de 2,4 GHz. Outros modelos e o pareamento não foram testados, veja o [Estado atual](#estado-atual).<br>
**Cuidado:** o rvt salva dados na memória do mouse. Ele salva um backup antes de alterar as configurações ou os botões de um perfil, veja [Segurança](#segurança).

## Sumário

- [Estado atual](#estado-atual)
- [Recursos](#recursos)
- [Baixar e executar](#baixar-e-executar)
- [Segurança](#segurança)
- [Usar o rvt](#usar-o-rvt)
- [Privacidade](#privacidade)
- [Compilar a partir do código](#compilar-a-partir-do-código)
- [Como funciona e estrutura do projeto](#como-funciona-e-estrutura-do-projeto)
- [Limitações e ideias](#limitações-e-ideias)
- [Créditos e licença](#créditos-e-licença)
- [Aviso legal](#aviso-legal)

## Estado atual

O rvt está na versão 0.1.1. O que foi e o que não foi conferido num mouse de verdade:

- **Testado em hardware real.** Um VT7 MAX (firmware do mouse 1.45) pelo receptor de 2,4 GHz (id USB `24AE:1416`; firmware do receptor lido como 30 e 175, mostrado como 0.30 e 1.75), no Windows 11, pela linha de comando:
  - ler o mouse e as configurações;
  - mudar configurações (as configurações testadas foram salvas, lidas de volta e depois desfeitas);
  - remapear um botão, e a recusa de tirar o último clique esquerdo;
  - criar, trocar e apagar um perfil;
  - salvar, vincular a um botão e apagar uma macro.

  A janela abriu e leu o mouse de verdade antes de ser redesenhada. Salvar pela janela não foi tentado em hardware real.
- **Implementado, não testado em hardware real.**
  - O pareamento do mouse com o receptor (`rvt pair`, a página Receptor). Só a consulta de leitura (`pair status`) rodou num receptor de verdade.
  - A conexão por cabo USB. Ela usa outro byte de link e nunca foi tentada.
  - O que um botão remapeado ou uma macro fazem quando são acionados. Só se conferiu que os dados ficam no mouse.
  - Salvar pela janela: o Aplicar nas páginas DPI, Desempenho, Sensor, Energia e Botões, e as páginas Macros, Perfis, Backup e Receptor. A janela só rodou contra o mouse e o receptor simulados.
  - Restaurar um backup (`rvt restore`, a página Backup).
- **Não oferecido.** Atualização de firmware e reset de fábrica. O código não tem nenhum dos dois, e a trava do transporte os recusa. Para isso ainda é preciso o aplicativo do fabricante.
- **Não testado.** Outros modelos VT. Os que usam o mesmo chip devem usar o mesmo protocolo, mas nenhum foi testado.

O rvt só roda no Windows. Mais de 570 testes automatizados o cobrem, e eles rodam sem nenhum aparelho.

## Recursos

### O que ele configura

| Configuração | Valores |
|---|---|
| Estágios de DPI | 1 a 7 estágios, 50 a 30.000 em passos de 50, com X e Y separados se quiser |
| Estágio ativo | Qualquer estágio habilitado |
| Taxa de polling | 125, 250, 500, 1000, 2000, 4000, 8000 Hz |
| Taxa de varredura dos botões | 1000, 2000, 4000, 8000 Hz |
| Modo do sensor | Office, balanced, firepower, hypercore, competitive, frenzy (conforme a taxa de polling) |
| Distância de levantamento | 0,7 a 1,7 mm |
| Sincronia de movimento, correção de ângulo, controle de ondulação, modo vidro | Ligado ou desligado |
| Ângulo do sensor | -30 a 30 graus |
| Atraso do clique (debounce) ao pressionar e ao soltar | 0 a 32 ms (acima de 16, só valores pares) |
| Repouso após | 2 a 120 min |
| Potência do rádio, aviso de bateria fraca | Adaptativa ou máxima; ligado ou desligado |
| Botões | Os dez botões: botão do mouse, tecla, combinação, até três teclas juntas, tecla de mídia, funções de DPI, sniper, disparo rápido, troca de polling, próximo perfil, próximo receptor, macro, rolagem, desativado, padrão |
| Macros | 12 macros: listar, ver, salvar a partir de um arquivo de texto, apagar, exportar |
| Perfis | 8 perfis: listar, trocar, criar (com cópia de outro, se quiser), renomear, apagar |
| Pareamento | Parear o mouse com o receptor de 2,4 GHz. Não testado em hardware real, veja o [Estado atual](#estado-atual) |

Ele também mostra a bateria, o DPI atual, as versões de firmware e a função de cada botão. Atualização de firmware e reset de fábrica não são oferecidos.

### A janela

A barra lateral mostra o mouse (nome, perfil ativo, tipo de conexão, bateria e DPI atual, com um botão para ler o mouse de novo) e uma página por assunto.

- **DPI, Desempenho, Sensor, Energia.** Os estágios e os eixos de DPI; a taxa de polling, a taxa de varredura dos botões e o modo do sensor; a distância de levantamento, o ângulo do sensor e as opções de correção; o tempo de repouso, o aviso de bateria fraca e a potência do rádio.
- **Botões.** O atraso do clique e a lista dos dez botões. Clicar num botão abre o seletor de função, com as abas Mouse, Roda (só nos dois botões da roda), Teclado (pressione a tecla enquanto o seletor espera, ou procure pelo nome), Combinação (Ctrl, Shift, Alt, Win e uma ou duas teclas; sem modificador, até três teclas), Mídia, DPI, Funções (sniper, disparo rápido, troca de polling, próximo perfil, próximo receptor), Macro (as macros que existem no mouse), Desativado e Padrão. A escolha vira uma alteração pendente, com um ponto azul na linha, e a linha fora do padrão ganha um botão para restaurá-lo. O rvt confere as regras do mouse sobre o perfil inteiro, já com a alteração: se alguma for quebrada (por exemplo, "Pelo menos um botão precisa continuar como clique esquerdo"), a página diz qual, oferece **Restaurar padrão** e bloqueia o Aplicar.
- **Macros.** Até doze, cada uma com a sua página: nome, modo de reprodução (repetir N vezes, alternar a cada clique, enquanto segurar) e eventos, que você digita ou grava.
- **Perfis.** Até oito: usar, renomear, apagar ou criar um na primeira posição livre, com a opção de copiar o perfil atual.
- **Backup.** Salvar um backup, listar os salvos e restaurar um deles depois de ver exatamente o que mudaria.
- **Receptor.** Firmware, modo de trabalho, endereço de rádio e tipo de conexão do receptor, mais o diálogo **Parear…**.
- **Preferências e Sobre.** Idioma (português ou inglês) e tema (sistema, claro ou escuro); Sobre mostra a versão, o que o rvt não faz, o modelo e o firmware do mouse e os arquivos que o rvt guarda.

### A linha de comando

O `rvt.exe` faz o mesmo por comandos: `list`, `info`, `status`, `get`, `set`, `buttons`, `keys`, `profile`, `macro`, `pair`, `backup`, `restore`, `dump` (lê a memória) e `help`. Veja [Usar a linha de comando](#usar-a-linha-de-comando).

### Capturas de tela

Todas as capturas são do modo de demonstração (mouse simulado), no tema escuro. A janela também tem tema claro. Em [docs/screenshots](docs/screenshots) estão todas as páginas nos dois temas e todos os estados em português, mais as oito imagens em inglês usadas no README em inglês.

<table>
<tr>
<td valign="top"><img src="docs/screenshots/dpi-dark-pending.png" alt="A página de DPI com três alterações pendentes e a barra flutuante com o botão Aplicar" width="380"><br>Alterações pendentes: os pontos azuis marcam as páginas e as linhas que mudaram, e a barra de baixo conta quantas são. Nada é enviado até o Aplicar.</td>
<td valign="top"><img src="docs/screenshots/performance-dark.png" alt="A página Desempenho com a taxa de polling e o modo do sensor" width="380"><br>Desempenho: taxa de polling, taxa de varredura dos botões e o modo do sensor, que cada taxa de polling guarda para si.</td>
</tr>
<tr>
<td valign="top"><img src="docs/screenshots/sensor-dark.png" alt="A página Sensor com a distância de levantamento, o ângulo do sensor e as opções de correção" width="380"><br>Sensor: distância de levantamento, ângulo do sensor e as opções de correção.</td>
<td valign="top"><img src="docs/screenshots/buttons-dark-picker.png" alt="O seletor de função do botão de baixo, na aba Combinação" width="380"><br>O seletor de função de um botão, aqui montando a combinação Ctrl+S.</td>
</tr>
<tr>
<td valign="top"><img src="docs/screenshots/backup-dark-compare.png" alt="A página Backup comparando um backup salvo com o mouse" width="380"><br>Restaurar um backup: só as configurações que diferem aparecem na lista, e nada é enviado até você confirmar.</td>
<td valign="top"><img src="docs/screenshots/receiver-dark-pair-confirm.png" alt="O diálogo de pareamento com o aviso de risco e as verificações antes de começar" width="380"><br>O diálogo de pareamento: o risco, as verificações e o endereço de rádio atual vêm primeiro, e o pareamento só começa depois que você digita a palavra.</td>
</tr>
</table>

## Baixar e executar

1. Baixe o `rvt-gui.exe` (a janela) e o `rvt.exe` (a linha de comando) no [release mais recente](https://github.com/matheusgomes062/rvt/releases/latest) (v0.1.1). O release também traz `LICENSE` e `THIRD-PARTY-NOTICES.txt`.
2. Abra o `rvt-gui.exe`, ou abra o PowerShell na pasta onde estão os arquivos e rode `.\rvt.exe help`.

Não há instalador. O rvt precisa do Windows 10 ou 11, 64 bits (testado no Windows 11), e de nenhum outro componente: o runtime de C vai dentro do executável. A janela precisa de um driver de vídeo com OpenGL 2.0 ou mais novo (qualquer driver de GPU comum tem). Se a janela não abrir, o `rvt.exe` continua funcionando.

**Os arquivos não são assinados.** Na primeira vez que você abrir uma cópia baixada, o Windows SmartScreen pode mostrar "O Windows protegeu o computador" com um link "Mais informações"; depois dele aparece o botão "Executar assim mesmo". Isso só quer dizer que o Windows não tem histórico de reputação do arquivo, o que é normal num programa novo e sem assinatura. O antivírus também pode perguntar. Se você prefere não abrir um executável baixado, [compile a partir do código](#compilar-a-partir-do-código). A seção [Privacidade](#privacidade) mostra como conferir o que uma compilação pode fazer.

**Onde ele guarda arquivos.** Em `%LOCALAPPDATA%\rvt`: os backups do perfil (`backups\`) e o `gui.txt` (idioma, tema e tamanho da janela). Nada mais é instalado e nada inicia com o Windows. Para remover o rvt por completo, apague os executáveis e a pasta `%LOCALAPPDATA%\rvt`.

**Modo de demonstração.** `rvt-gui.exe --demo` abre a janela com um mouse e um receptor simulados, para você olhar sem ter um mouse. Ele não toca em nenhum aparelho e guarda os backups só na memória.

## Segurança

- **Um backup é salvo antes das alterações nas configurações e nos botões de um perfil.** Antes do primeiro salvamento de `set`, `restore`, `profile create --copy-from` e `profile delete` (na linha de comando dá para pular isso com `--no-backup`), e de Aplicar, Restaurar, **Novo perfil** com cópia e apagar um perfil na janela, o rvt salva o perfil inteiro em `%LOCALAPPDATA%\rvt\backups`. Um backup pode ser restaurado pela página Backup ou com `rvt restore`. As macros não fazem parte do backup de um perfil: salvar sobre uma macro ou apagá-la não guarda nada e não dá para desfazer. Trocar ou renomear um perfil também não salva backup.
- **Feche o aplicativo do fabricante enquanto usa o rvt.** Dois programas mandando comandos ao mouse ao mesmo tempo podem trocar as respostas um do outro. O rvt procura o `A HUB.exe` e avisa quando ele está aberto: a janela mostra uma faixa, e a linha de comando imprime um aviso antes dos comandos que salvam no mouse.
- **O pareamento pode deixar o mouse sem a conexão sem fio.** O pareamento nunca foi executado num mouse de verdade. Se parar no meio, o mouse perde a conexão de 2,4 GHz até ser pareado de novo; pelo cabo USB ele continua funcionando. Para isso o rvt fala só com o receptor, exige exatamente um receptor ligado e o cabo do mouse desconectado, mostra o risco e o endereço de rádio atual e só começa depois que você digita a palavra `pair` (`parear` na janela em português). Se algo der errado, ele tira o receptor do modo de pareamento e diz em que estado parou e qual comando recupera (`rvt pair exit`, ou **Sair do modo de pareamento** na janela).
- **Apagar é definitivo.** Ao apagar um perfil, o firmware devolve as configurações dele ao padrão. Por isso o rvt salva um backup antes e pede confirmação. O perfil 1 nunca pode ser apagado. Uma macro apagada não volta, e uma macro usada por um botão não pode ser apagada.
- **Se o mouse não responde, provavelmente ele está em repouso.** Mexa o mouse. A janela tenta de novo assim que ele acordar, e as alterações que você fez ficam na janela até o mouse responder. Se continuar falhando, desconecte e conecte de novo o receptor ou o cabo.
- **Se um salvamento falhar no meio,** a mensagem diz em que estado o mouse ficou e qual comando ou botão termina ou desfaz a alteração.

## Usar o rvt

### Usar a janela

**Alterações pendentes.** O que você muda em DPI, Desempenho, Sensor, Energia e Botões fica pendente. A barra de baixo conta as alterações, e só o **Aplicar** envia para o mouse; **Descartar** volta ao que o mouse tem. Um ponto azul na barra lateral marca a página com alterações pendentes. Se uma regra do mouse quebra, o Aplicar fica bloqueado e a página diz o motivo. Se você fechar a janela com alterações pendentes, ela pergunta antes ("Fechar sem aplicar?"). Perfis, Macros, Backup e o pareamento valem na hora e não passam pelo Aplicar.

**Atalhos.** Valem só com a janela do rvt em foco, e não enquanto há um diálogo aberto, um campo de texto em edição, uma tecla sendo escolhida ou uma macro sendo gravada.

| Teclas | Ação |
|---|---|
| Ctrl+S | Aplicar (na página de uma macro: salvar a macro no mouse) |
| F5 | Ler o mouse de novo (procurar de novo quando não há mouse conectado) |
| Ctrl+1 a Ctrl+9, Ctrl+0 | Abrir as dez primeiras páginas na ordem da barra lateral, de DPI a Preferências |
| Esc | Fechar o diálogo aberto (por exemplo o seletor de função); parar a gravação de uma macro |

**Perfis.** O mouse guarda até oito; a lista mostra os perfis que existem (nome e "Em uso" no ativo) e "N de 8 perfis". **Usar**, renomear (lápis), apagar (lixeira) e **Novo perfil** valem na hora. **Novo perfil** usa a primeira posição livre; com `rvt profile create N NOME` você escolhe a posição. Se houver alterações pendentes, trocar de perfil pergunta antes se é para aplicar ou descartar. Criar um perfil pede um nome de 1 a 16 bytes (um nome mais longo é cortado em 16 bytes, e a janela avisa) e pode copiar as configurações do perfil atual. Apagar diz o que acontece: o mouse restaura esse perfil ao padrão de fábrica, um backup é salvo antes e, se for o perfil ativo, o mouse passa para o perfil 1. O perfil 1 não pode ser apagado. Quando o próprio mouse troca de perfil (um botão "próximo perfil"), a janela acompanha sem sair da página em que você está.

**Macros.** Uma macro é uma sequência de teclas e cliques com as esperas entre eles. **Gravar** capta as teclas e os cliques que você faz dentro da área marcada da janela, com o tempo entre eles; Esc ou o mesmo botão param. Só a janela do rvt é ouvida, e só enquanto grava. **Salvar no mouse** e **Apagar macro** valem na hora. A barra de baixo mostra gravando, conferindo (o mouse leva 4 segundos para salvar), salvo ou o erro. Uma macro usada por um botão não é apagada: a janela diz quais botões a usam. Uma edição não salva fica só na página da macro, e sair dela ou escolher outra macro pergunta antes se é para descartar.

**Backup e restauração.** **Salvar backup** guarda as configurações atuais; a lista mostra a data, o perfil e o firmware de cada backup. **Restaurar…** compara o backup com o mouse e lista só o que mudaria. Nada é enviado até você confirmar, e os botões, o nome do perfil e o resto não mudam.

**Pareamento.** **Parear…** na página Receptor abre o diálogo. Primeiro ele mostra o risco, o endereço de rádio atual e as condições (um só receptor, cabo do mouse desconectado), e o botão **Iniciar pareamento** só se habilita depois que você digita "parear" ("pair" na janela em inglês). Depois ele pede que você desligue e ligue o mouse e segure os botões esquerdo, do meio e direito juntos por 3 segundos. Durante o pareamento a janela não faz mais nada e o diálogo não fecha; se você fechar a janela, o rvt tira o receptor do modo de pareamento antes (`A1 84` e a conferência do modo) e só então fecha. No fim aparece o endereço de rádio novo ou o estado exato em que o receptor ficou, com o botão de recuperação indicado pelo rvt (**Sair do modo de pareamento** ou **Tentar de novo**). Não testado em hardware real.

**Idioma e tema.** Os dois seguem o Windows até você escolher em **Preferências**. Sem mouse, com mais de um, com o mouse em repouso ou depois de um erro, a janela diz o que houve e o que fazer.

### Usar a linha de comando

```powershell
rvt info                      # tipo de conexão, ids e versões de firmware
rvt status                    # bateria, DPI e polling atuais
rvt get                       # todas as configurações do perfil
rvt set polling=1000 dpi-stage=3
rvt set dpi-list=800,1600,3200
rvt --dry-run set sleep=30    # mostra o que seria enviado, sem salvar
rvt backup meu-perfil.txt
rvt restore meu-perfil.txt
rvt buttons                   # os dez botões e o que cada um faz
rvt set button.back=media:volume-down button.forward=media:volume-up
rvt set button.bottom=macro:1 # a macro 1 precisa existir
rvt keys                      # nomes de teclas e de teclas de mídia
rvt profile list
rvt profile create 2 Jogos --copy-from 1
rvt profile switch 2
rvt macro save 1 clique.txt   # lê o arquivo e salva na macro 1 (UTF-8)
rvt macro list
rvt pair status               # só leitura
rvt help
```

Um arquivo de macro (`clique.txt`) é texto simples, um evento por linha:

```text
name Clique duplo
play repeat 1
click left 20 50
click left 20
```

Códigos de saída: 0 ok, 1 erro de uso ou de validação, 2 nenhum aparelho encontrado, 3 erro do aparelho ou do protocolo.

<details>
<summary>Referência dos comandos: todos os comandos, opções e parâmetros</summary>

**Comandos**

| Comando | O que faz |
|---|---|
| `list` | Interfaces HID dos aparelhos Rapoo conectados; marca as duas que o rvt usa |
| `info` | Tipo de conexão, ids de produto, versões de firmware, modo de trabalho |
| `status [--timeout S]` | Espera um relatório de status (padrão 8 s) e o imprime decodificado |
| `get [--json] [--buttons]` | Lê o perfil e imprime todas as configurações |
| `set CHAVE=VALOR ...` | Muda configurações e botões (parâmetros abaixo) |
| `buttons [--json]` | Os dez botões do perfil e o que cada um faz |
| `keys` | Os nomes de tecla e de tecla de mídia que `key:`, `combo:`, `keys:` e `media:` aceitam |
| `profile list` | Os 8 perfis: nome, existente ou vazio, qual está ativo |
| `profile switch N` | Passa o mouse para um perfil que já existe |
| `profile create N NOME [--copy-from M]` | Preenche uma posição vazia com um perfil com nome; `--copy-from` copia todas as configurações e os dez botões do perfil M |
| `profile rename N NOME` | Renomeia um perfil que existe |
| `profile delete N` | Apaga um perfil (nunca o 1); o firmware também devolve as configurações dele ao padrão, por isso um backup é salvo antes |
| `macro list` | As 12 macros: número, nome, modo de reprodução, número de eventos |
| `macro show N` | Imprime a macro N no formato de texto |
| `macro save N ARQUIVO [--name NOME]` | Salva uma macro a partir de um arquivo de texto na posição N. O nome vem da linha `name` do arquivo, a menos que se use `--name`; sem nenhum dos dois, é `MacroN`. Pergunta antes de substituir uma macro, a menos que se use `--yes` |
| `macro delete N` | Apaga a macro N (recusado enquanto um botão de qualquer perfil a usa) |
| `macro export N ARQUIVO` | Salva a macro N num arquivo de texto; recusa sobrescrever o ARQUIVO sem `--yes` |
| `pair status` | Só leitura: o modo de trabalho e o endereço de rádio do receptor |
| `pair exit` | Tira o receptor do modo de pareamento (o comando de recuperação) |
| `pair` | Pareia o mouse com o receptor. Não testado em hardware real |
| `backup [ARQUIVO]` | Salva um backup do perfil (sem ARQUIVO: em `%LOCALAPPDATA%\rvt\backups`) |
| `restore ARQUIVO` | Aplica as configurações encontradas num backup (só configurações, nunca os slots dos botões, o nome nem o checksum); pergunta antes, a menos que se use `--yes` |
| `dump ENDEREÇO TAMANHO` | Dump hexadecimal, só de leitura (ENDEREÇO em hexadecimal, TAMANHO em decimal, no máximo 4096) |
| `help` | A ajuda embutida |

**Opções**

| Opção | Significado |
|---|---|
| `--profile N` | Perfil 1 a 8 (padrão 1), para `get`, `set`, `buttons`, `backup`, `restore` |
| `--pid HEX` | Id de produto USB do aparelho a usar |
| `--link wired\|wireless` | Padrão: wired quando o id de produto é 0x4000 ou mais |
| `--dry-run` | Lê e valida, imprime os frames, não salva nada no mouse (`set`, `restore`) |
| `--no-wait` | Não espera o mouse salvar (não vale para macros e pareamento) |
| `--no-backup` | Não salva um backup antes do primeiro salvamento (só onde um é feito: `set`, `restore`, `profile create --copy-from`, `profile delete`) |
| `-y`, `--yes` | Não pede confirmação; `macro export` sobrescreve um arquivo existente. Nunca pula a palavra do `pair` |
| `--name NOME` | O nome de uma macro, para `macro save` |
| `--copy-from M` | O perfil a copiar, para `profile create` |
| `-v`, `--verbose` | Imprime cada frame enviado e cada resposta recebida, em hexadecimal |
| `-h`, `--help` | Imprime a ajuda embutida |

**Parâmetros do `set`** (vários por chamada)

| Parâmetro | Valores |
|---|---|
| `polling` | 125, 250, 500, 1000, 2000, 4000, 8000 |
| `key-scan` | 1000, 2000, 4000, 8000 |
| `sensor-mode` | office, balanced, firepower, hypercore, competitive, frenzy: para a taxa de polling que valerá depois do comando, e só os modos que o software do fabricante oferece nessa taxa |
| `dpi-stage` | Estágio ativo, a partir de 1, no máximo a quantidade habilitada |
| `dpi-stages` | Quantidade habilitada, 1 a 7 |
| `dpi.N` | `V` ou `X,Y`: o DPI do estágio N (1 a 7) |
| `dpi-list` | `V1,V2,...`: 1 a 7 valores, que viram os estágios 1 a k e a quantidade habilitada k |
| `lod` | Distância de levantamento, 0,7 a 1,7 em passos de 0,1 (na linha de comando, com ponto: `0.7`) |
| `motion-sync`, `angle-snap`, `ripple`, `glass` | `on` ou `off` |
| `sensor-angle` | -30 a 30 |
| `debounce-press`, `debounce-release` | 0 a 32 (acima de 16, só valores pares) |
| `sleep` | 2 a 120 minutos |
| `rf-power` | `adaptive` ou `max` |
| `low-battery-light` | `on` ou `off` |
| `button.NOME` | A função de um botão. NOME é left, middle, right, dpi-up, dpi-down, forward, back, wheel-up, wheel-down ou bottom |

Os valores de DPI vão de 50 a 30000, em múltiplos de 50. Estágios e perfis começam em 1 na linha de comando.

**Funções de botão** (`button.NOME=AÇÃO`)

| Ação | Função |
|---|---|
| `left`, `right`, `middle`, `back`, `forward` | Um botão do mouse |
| `key:NOME` | Uma tecla do teclado |
| `combo:MOD+...+TECLA[+TECLA2]` | Uma combinação, por exemplo `combo:ctrl+c` |
| `keys:T1[+T2[+T3]]` | Até três teclas juntas |
| `media:NOME` | Uma tecla de mídia, por exemplo `media:volume-up` |
| `dpi-up`, `dpi-down`, `dpi-cycle-up`, `dpi-cycle-down` | Funções de DPI |
| `sniper`, `fire`, `polling-switch`, `profile-next`, `receiver-next` | Modo sniper, disparo rápido, troca da taxa de polling, próximo perfil, próximo receptor |
| `macro:N` | Macro 1 a 12 (ela precisa existir e ter pelo menos um evento) |
| `wheel-up`, `wheel-down`, `wheel-left`, `wheel-right` | Rolagem, só nos botões da roda |
| `disabled` | O botão não faz nada |
| `default` | O padrão do próprio botão |

Pelo menos um botão continua sendo um clique esquerdo comum, e os dois botões da roda só aceitam funções de roda. Os slots dos botões que este mouse não tem (slots 7, 8, 11, 12 e 14 do perfil) nunca são salvos. `rvt keys` lista os nomes de tecla.

**Formato do arquivo de macro** (um evento por linha, `#` começa um comentário)

| Linha | Significado |
|---|---|
| `name TEXTO` | 1 a 16 bytes em UTF-8 |
| `play repeat N`, `play once`, `play toggle`, `play held` | N de 1 a 65533. Toggle: o botão inicia e para a macro. Held: ela toca enquanto o botão estiver pressionado |
| `down TECLA [ESPERA]`, `up TECLA [ESPERA]` | Pressionar e soltar uma tecla, com ESPERA ms (0 a 32767) depois |
| `mousedown BOTÃO [ESPERA]`, `mouseup BOTÃO [ESPERA]` | left, right, middle, back, forward |
| `wheel up\|down\|left\|right [ESPERA]` | Um passo da roda |
| `move X Y [ESPERA]` | Movimento do ponteiro, -2048 a 2047 |
| `tap TECLA [SEGURAR [ESPERA]]` | Pressiona, espera SEGURAR (padrão 20 ms), solta, espera ESPERA |
| `click BOTÃO [SEGURAR [ESPERA]]` | O mesmo para um botão do mouse |
| `wait MS` | Soma à espera do evento anterior |

`macro show` e `macro export` também imprimem o que uma macro feita por outra ferramenta pode conter, para que nada lido do mouse se perca e o texto leia de volta a mesma macro: `pointer BOTÕES X Y V H [ESPERA]` (um evento de ponteiro completo), `rawdown CÓDIGO [ESPERA]` e `rawup CÓDIGO [ESPERA]` (um código de evento que o rvt não conhece, mantido como foi lido) e um `flag` no fim de `wheel`, `move` e `pointer` (mantém o bit de pressão como foi lido). O `rvt help` explica cada um. Uma macro tem no máximo 4080 bytes (cerca de 1350 eventos de tecla). No modo toggle, uma espera de 0 vira 20 ms.

**Notas de comportamento**

- **Botões.** As regras acima valem para os dez slots como eles ficariam depois da alteração. `default` salva o padrão explícito do botão. Quando uma alteração passa o clique esquerdo de um botão para outro (por exemplo `button.left=key:a button.forward=left`, ou trocar esquerdo e direito), o botão que passa a ser o clique esquerdo é salvo primeiro. Assim, se um salvamento falhar no meio, o perfil nunca fica sem clique esquerdo. O mesmo vale para `profile create --copy-from`.
- **Macros.** Ao salvar, o rvt segue a sequência do protocolo, espera 4 s, lê a macro de volta e, se ela não ficou, salva de novo (até 3 tentativas). Um salvamento que não recebe resposta também conta como "não ficou" e repete a sequência inteira. Se mesmo assim falhar, a mensagem diz que a macro pode estar com o corpo salvo pela metade e quais comandos consertam (`macro save` de novo, ou `macro delete`). Uma macro usada por um botão de qualquer perfil não pode ser apagada, nem trocada por um arquivo sem eventos. O arquivo tem de ser UTF-8 (com ou sem marca BOM). Um arquivo UTF-16, que o PowerShell 5 escreve com `>` ou `Out-File`, é recusado com uma mensagem que diz isso; use `Set-Content -Encoding utf8`.
- **Perfis.** O firmware devolve as configurações de um perfil ao padrão quando o nome é apagado; por isso o `delete` pede confirmação e salva um backup antes. O perfil 1 nunca é apagado. Se um `create --copy-from` ou um `delete` parar no meio, o erro diz em que estado o perfil ficou (existe, foi apagado), quais campos já foram salvos, onde está o backup e qual comando termina ou desfaz o trabalho.
- **Numeração.** Na linha de comando os perfis vão de 1 a 8 (a opção `--profile` e toda a saída). O arquivo de backup continua com `profile:` de 0 a 7.
- **Pareamento.** `rvt pair`, `rvt pair status` e `rvt pair exit` falam só com o receptor, nunca com o mouse, e só rodam com exatamente um receptor ligado. `rvt pair status` só lê. `rvt pair` mostra os passos, o risco e o endereço de rádio atual, e só continua se você digitar a palavra `pair`; nenhuma opção pula isso, nem `--yes`. Ele recusa começar se algum aparelho da Rapoo estiver ligado por cabo USB: tire antes o cabo do mouse. Depois que o receptor entra no modo de pareamento (`A0 81`), toda saída que não seja o sucesso (frame recusado ou sem resposta, o tempo esgotado, Ctrl+C, erro interno) envia `A1 84` e confere que o modo voltou a 0. O Ctrl+C não mata o programa nesse trecho: ele é guardado e a limpeza roda primeiro. Se o receptor sumir do USB (segundo a análise do protocolo do fabricante, isso provavelmente acontece quando ele guarda o endereço novo), o programa espera até 5 s por um receptor com o mesmo id de produto, reabre e continua; com dois receptores iguais, não reabre nenhum. A espera é limitada por tempo e não só por contagem: no máximo 45 s (35 s de leituras mais 10 s de folga), como o texto do passo 4 diz. Em qualquer falha o programa diz em que estado parou e qual comando recupera. Um endereço de rádio que não pôde ser lido aparece como "não pôde ser lido", nunca como zeros. `rvt pair exit` sempre tira o receptor do modo de pareamento.

</details>

## Privacidade

A privacidade é o primeiro requisito do projeto. O que o rvt não faz:

- Não usa rede. Nenhum dos dois executáveis importa biblioteca de rede, e o código-fonte não tem código de rede.
- Não tem login, conta, telemetria, anúncio nem verificação de atualização.
- Não inicia com o Windows, não instala serviço e não fica na bandeja.
- Não lê a área de transferência, a lista de programas instalados nem a janela ativa.
- Não lê o teclado fora da própria janela. O seletor de tecla e a gravação de macro usam só os eventos de tecla que a janela do rvt recebe enquanto está em foco, e não há gancho global de teclado. Se a janela perde o foco (Alt+Tab, um clique em outra janela), a gravação para na hora, e as teclas que ficaram pressionadas sem soltar não entram na macro.
- Não atualiza o firmware e não faz reset de fábrica. Os dois não existem no código, e a trava do transporte os recusa.
- Não salva nada nos botões que o mouse não tem (slots 7, 8, 11, 12 e 14 do perfil).

**A única coisa que ele olha fora do mouse.** Para avisar que o app do fabricante está aberto (as respostas dele e as do rvt podem se misturar), o rvt percorre a lista de processos em execução do Windows e compara o nome de cada executável com `A HUB.exe`, sem diferenciar maiúsculas de minúsculas. Na janela, isso acontece ao ler o perfil, a cada relatório de status do mouse (cerca de 3 s) e antes de cada salvamento. Na linha de comando acontece uma vez, ao começar, e só nos comandos que salvam no mouse ou usam o receptor (`set`, `restore`, `profile switch|create|rename|delete`, `macro save|delete`, `pair`, `pair status`, `pair exit`). Só esse nome é comparado; nada mais da lista é guardado, mostrado nem enviado. O código está em `src\hid_windows.rs` (`vendor_app_running`).

**O que ele lê do Windows, localmente.** Só para a janela: o idioma (primeiro as variáveis `LC_ALL`, `LC_MESSAGES` e `LANG`, depois o idioma de exibição do Windows), o fuso horário (para mostrar a hora dos backups), se as animações estão ligadas e a configuração de tema claro ou escuro (lida pela biblioteca da janela). A janela também define as cores da própria barra de título por uma chamada do Windows. Nada disso sai do computador.

**O que ele salva.** Só estes arquivos: em `%LOCALAPPDATA%\rvt`, os backups do perfil (`backups\`) e o `gui.txt` (idioma, tema e tamanho da janela, salvos quando você muda um deles ou redimensiona a janela); e, só quando você manda, o arquivo de macro que `rvt macro export` salva onde você indicar, ou o arquivo de backup que `rvt backup ARQUIVO` salva onde você indicar. O modo de demonstração não salva nada, exceto que `--demo --screenshot ARQUIVO` salva a imagem ARQUIVO. `rvt-gui.exe --icon PASTA`, um modo para desenvolvedores que não abre janela nem toca no mouse, salva os três arquivos do ícone (`rvt.ico`, `icon-256.png`, `icon-512.png`) em PASTA.

**Como conferir você mesmo:**

```powershell
cargo tree -p rvt -e normal        # o núcleo não tem dependências
cargo tree -p rvt-gui -e normal    # a janela usa eframe/egui, png e raw-window-handle
dumpbin /dependents rvt-gui.exe
```

A saída do `dumpbin` (ele vem com as ferramentas de C++ do Visual Studio) não deve listar `ws2_32`, `winhttp`, `wininet` nem `urlmon`. Você também pode procurar código de rede no código-fonte: `src\` e `gui\src\` não têm nenhum.

## Compilar a partir do código

Você precisa de:

- Rust 1.95 ou mais recente, com o toolchain `x86_64-pc-windows-msvc`. A janela exige essa versão (eframe e egui 0.37) e usa a edição 2024; o núcleo usa a edição 2021 e não tem dependências.
- O componente de C++ do Visual Studio ("Desenvolvimento para desktop com C++"), para o linker.

```powershell
cargo build --release --workspace
cargo test --workspace
```

Os executáveis ficam em `target\release`: `rvt.exe` e `rvt-gui.exe`. Os dois levam o ícone do app, `assets\rvt.ico`: um script de build para cada um (`build.rs` para a linha de comando, `gui\build.rs` para a janela, os dois usando `build\icon_res.rs`) transforma o ícone num arquivo de recursos e o entrega ao linker, sem `rc.exe` e sem crate a mais. Num alvo que não seja Windows MSVC, ou se o arquivo faltar, a compilação só avisa e os executáveis ficam sem ícone. O `.cargo\config.toml` define `-C target-feature=+crt-static`, que liga o runtime de C de forma estática para que os dois rodem sem o redistribuível do Visual C++. As compilações de release usam `opt-level = "s"`, LTO e remoção de símbolos (veja o `Cargo.toml`).

Se o caminho da pasta for muito longo, o linker falha com `LNK1104`. Use uma pasta mais curta ou aponte `CARGO_TARGET_DIR` para uma:

```powershell
$env:CARGO_TARGET_DIR = 'C:\t\rvt'
```

**Binários de release.** Quem mantém o projeto gera os binários de um release com `scripts\release.ps1`, e não com um `cargo build --release` simples: o script tira os caminhos da máquina de dentro dos executáveis, procura por sobras e só então copia `rvt.exe`, `rvt-gui.exe`, `LICENSE` e `THIRD-PARTY-NOTICES.txt` para a pasta indicada em `-Out` (padrão `dist`). A pasta `dist` não está no git; os arquivos compilados são anexados ao release no GitHub. O `scripts\third_party_notices.py` gera de novo o `THIRD-PARTY-NOTICES.txt` a partir do `cargo metadata` e do `cargo tree` (offline, então os crates já precisam estar baixados): `python scripts/third_party_notices.py . THIRD-PARTY-NOTICES.txt`.

**Capturas de tela.** As imagens de `docs\screenshots` vêm do modo de demonstração da janela (um mouse simulado, sem tocar em nenhum aparelho). Para gerá-las de novo:

```powershell
cargo build -p rvt-gui
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\screenshots.ps1
```

O script usa `target\debug\rvt-gui.exe` (ou `$env:CARGO_TARGET_DIR\debug`, ou o que o parâmetro `-Exe` indicar) e escreve em `docs\screenshots` (`-Out` muda a pasta). O script começa apagando os arquivos PNG da pasta de saída. Ele gera o conjunto em português (todas as páginas nos dois temas, mais cada estado no tema escuro) e o conjunto em inglês usado pelo README em inglês, com nomes `<página>-<tema>-en[-<estado>].png`. Uma imagem avulsa sai de `rvt-gui.exe --demo --screenshot ARQUIVO --page dpi --theme dark --lang pt`.

**Ícone.** O ícone é desenhado pelo próprio código da janela (`gui\src\app_icon.rs`), a mesma imagem que a janela mostra na barra de título e na barra de tarefas. Para gerar de novo o `assets\rvt.ico` (de 16 a 256 px) e o `docs\icon.png` (a imagem no topo deste README):

```powershell
cargo build -p rvt-gui
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\icon.ps1
```

O script encontra o `rvt-gui.exe` do mesmo jeito que o script das capturas e roda `rvt-gui.exe --icon PASTA`, que não abre janela nem toca em nenhum aparelho. Depois, compile de novo para que os executáveis levem o ícone novo. Um teste falha se os arquivos do repositório não baterem mais com o código.

## Como funciona e estrutura do projeto

**Como uma alteração é salva.** Toda alteração nas configurações ou nos botões de um perfil passa pelo mesmo caminho, na janela e na linha de comando (macros, troca e renomeação de perfis e pareamento têm sequências próprias, descritas nas notas de comportamento da referência dos comandos):

1. O valor é validado antes de qualquer coisa ser salva.
2. O valor atual é lido. Se já for igual, nada é enviado.
3. Antes do primeiro salvamento, o perfil inteiro é salvo em `%LOCALAPPDATA%\rvt\backups`.
4. O valor é salvo e lido de volta. Se a leitura não bater, o programa para.
5. O firmware salva sozinho uns 2 a 3 segundos depois e atualiza o checksum do bloco. O programa espera esse checksum mudar para confirmar que ficou salvo.

A camada de transporte tem uma trava: uma lista explícita do que pode sair do programa. Entram nela as leituras de memória, a consulta de informação, o salvamento nos campos de configuração e nos dez botões, no nome do perfil, no byte do perfil ativo e nos corpos e nomes das macros e, para o receptor, só `B0` (a consulta de informação), `A7` (modo de trabalho), a leitura da memória do receptor e os frames de pareamento `A0 81`, `A1 8F` com quatro bytes e `A1 84`. Todo o resto é recusado. Reset de fábrica e a interface de firmware não existem no código.

**Estrutura.**

- `src/`: o crate do núcleo `rvt` e a linha de comando (`rvt.exe`). Tem zero dependências. Só o `hid_windows.rs` contém código `unsafe` (as chamadas ao Windows); o resto é puro e testável sem hardware. O `fake.rs` é o mouse e o receptor simulados em memória: os testes o usam, e o modo de demonstração da janela (`--demo`) também, pelo recurso `demo`.
- `gui/`: o crate da janela `rvt-gui` (eframe/egui 0.37, `#![forbid(unsafe_code)]`). A fonte Inter vai embutida a partir de `gui/assets`.
- `assets/rvt.ico`: o ícone dos dois executáveis, gerado pelo `scripts/icon.ps1`.
- `build.rs`, `gui/build.rs` e `build/icon_res.rs`: os scripts de build que embutem o ícone no `rvt.exe` e no `rvt-gui.exe` (só com a biblioteca padrão).
- `tests/fixtures/`: um bloco de perfil lido de um VT7 MAX, para os testes.
- `docs/PROTOCOL.md`: o protocolo como foi verificado num VT7 MAX: interfaces HID, comandos e respostas, o mapa de memória, perfis, macros e pareamento, e o que o rvt faz com cada um. Foi escrito para fins de interoperabilidade, a partir do tráfego USB observado, de leituras de teste do aparelho (sem alterar nada) e da leitura do configurador web do fabricante como texto. Este repositório não inclui código, firmware nem arte do fabricante.
- `docs/screenshots/`: as imagens, do modo de demonstração. `docs/icon.png`: o ícone em 256 px, para este README.
- `scripts/`: `screenshots.ps1` (as imagens), `icon.ps1` (o ícone), `release.ps1` (a compilação de release) e `third_party_notices.py` (os avisos).
- `LICENSE` e `THIRD-PARTY-NOTICES.txt`: as licenças.

## Limitações e ideias

O que não foi comprovado e o que falta estão no [Estado atual](#estado-atual). Além disso:

- Ele usa a API HID do Windows diretamente, então não há versão para Linux nem macOS.
- As funções de rolagem lateral (`wheel-left`, `wheel-right`) são salvas como o aplicativo do fabricante as salva, mas não foram testadas num mouse.
- A janela precisa de um mouse para mostrar as configurações. Sem ele, só explica o que fazer; o modo de demonstração permite olhar.
- Ideias: releases assinados, testes em mais modelos VT, e testes de salvar pela janela e do pareamento em hardware real, se você puder fazê-los com segurança.

## Créditos e licença

O formato dos comandos e boa parte do mapa de memória foram documentados primeiro por [pedro3z0/rapoo-software-linux](https://github.com/pedro3z0/rapoo-software-linux) (MIT). O rvt é uma implementação independente em Rust e não contém código desse projeto; as descobertas dele foram conferidas num VT7 MAX, e o que não foi conferido está marcado como "from reference" em [docs/PROTOCOL.md](docs/PROTOCOL.md).

A janela leva embutida a fonte [Inter](https://github.com/rsms/inter) e é feita com [egui e eframe](https://github.com/emilk/egui).

O rvt tem licença MIT ([LICENSE](LICENSE)). A fonte Inter embutida (`gui/assets/Inter-opsz-wght.ttf`) é © 2016 The Inter Project Authors, sob a SIL Open Font License 1.1 (`gui/assets/Inter-OFL.txt`), e não é coberta pela licença MIT. Os executáveis também incluem as fontes padrão do egui e crates Rust, todos sob licenças abertas próprias (MIT, Apache-2.0, OFL 1.1, Ubuntu Font Licence e outras); veja [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). O release no GitHub traz `LICENSE` e `THIRD-PARTY-NOTICES.txt`.

## Aviso legal

O rvt é um projeto independente e não oficial. Não tem vínculo com a Rapoo nem com empresas ligadas a ela, e não é endossado, patrocinado nem mantido por elas. "Rapoo", "VT7 MAX", "A HUB" e outros nomes de produtos são marcas ou marcas registradas dos seus donos e aparecem aqui só para identificar o hardware e o software com que o rvt funciona. "Windows" é marca da Microsoft Corporation. As notas de protocolo em `docs/` foram escritas para fins de interoperabilidade, a partir do tráfego USB observado, de leituras de teste do aparelho e da leitura do configurador web do fabricante como texto; o rvt não contém código, firmware nem arte do fabricante.

O rvt salva dados na memória interna do mouse e pode alterar o pareamento do receptor. Use por sua conta e risco: um salvamento errado ou interrompido pode deixar uma configuração, um perfil ou o pareamento num estado que você terá de restaurar com o software do fabricante ou pareando de novo. Faça um backup antes (`rvt backup` / página Backup). O rvt é fornecido "no estado em que se encontra", sem garantia de qualquer tipo, conforme a licença MIT ([LICENSE](LICENSE)); os autores não respondem por danos a aparelhos, dados ou qualquer outra coisa.
