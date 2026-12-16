[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · **Português** · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**Um velocímetro GPS para Android que guarda tudo para si: sem anúncios, sem rastreadores, sem telemetria, sem conta. Tudo acontece no seu telefone.**

O Needle é escrito em Rust com [Slint](https://slint.dev) e publicado sob a licença MIT.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Tela principal">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Configurações">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Dados offline">
</p>

## O que ele faz

- Mostra sua velocidade em um mostrador e em números, em km/h, mph, m/s ou nós, com uma segunda velocidade em outra unidade.
- Mantém à vista a velocidade máxima, a distância percorrida (se você ativar o contador) e a precisão do GPS.
- Dá o nome da rua em que você está, a partir de dados guardados no telefone. Nenhum mapa é desenhado, nunca.
- Avisa acima de um limite de velocidade, digitado à mão ou próprio da rua, por cor, som e vibração, à sua escolha.
- Modo HUD: só a velocidade, espelhada, para ser lida no reflexo do para-brisa.
- Temas claro e escuro, fundo preto puro para telas OLED, seis cores de destaque, retrato e paisagem.
- Fala 13 idiomas e segue o idioma e o tamanho de texto do telefone.

## Privacidade

- Sua posição é lida do GPS do telefone, usada para calcular o que aparece na tela e esquecida. Ela nunca é guardada nem enviada a lugar algum.
- A única coisa que o aplicativo pode guardar sobre seus trajetos é o contador de distância, e só se você o ativar.
- Nada é registrado em logs, nada roda em segundo plano e o backup em nuvem do Android fica desativado para o aplicativo.
- Permissões: localização, e acesso à Internet para uma única finalidade: baixar os dados de ruas offline que você pedir, a partir das publicações deste projeto no GitHub. Como qualquer site, o GitHub vê então seu endereço IP; nada sobre você ou sua posição é enviado.
- Uma segunda variante do aplicativo, `offline`, não tem permissão de Internet nem código de rede algum.

## Nomes de ruas offline

Os nomes das ruas e os limites de velocidade vêm do [OpenStreetMap](https://www.openstreetmap.org/copyright). No aplicativo você escolhe as áreas que quer (um continente, um país, uma região ou um distrito) e ele as baixa uma única vez; áreas que se sobrepõem compartilham seus arquivos. Os dados são © colaboradores do OpenStreetMap, sob a Open Database License. [tools/README.md](../tools/README.md) descreve como são produzidos e publicados.

## Como obter

Baixe o APK da última publicação deste repositório ou compile você mesmo. Este comando executa o aplicativo em um computador, com um trajeto simulado no lugar do GPS:

```sh
cargo run -p needle-app
```

Para compilar os APKs Android, com o SDK do Android, o NDK, o JDK 21, o Gradle e o `cargo-ndk` instalados:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) traz as versões exatas, explica a assinatura e diz como adicionar um idioma.

## Como é construído

- `core/`: a lógica, independente do Android e testada em qualquer computador (unidades, filtragem, distância, busca de rua, dados offline).
- `app/`: a interface Slint, suas traduções, a pequena ponte para o Android e o simulador de desktop.
- `tools/`: o gerador dos dados offline.

Cada dependência tem um motivo para estar ali:

| Crate | Por quê |
|---|---|
| `slint`, `slint-build` | A interface do usuário e seu compilador. |
| `jni` | Chama os serviços do Android que o Slint não cobre: localização, permissão, som, vibração, idioma. |
| `serde`, `serde_json` | As configurações e a lista de áreas para baixar são JSON. |
| `memmap2` | Lê os dados de ruas do disco sem carregar arquivos inteiros. |
| `ruzstd` | Descompacta os dados de ruas, em Rust puro. |
| `sha2` | Verifica se um arquivo baixado é o que foi publicado. |
| `ureq`, `rustls` | Downloads HTTPS do GitHub; ausentes da variante `offline`. |
| `i-slint-backend-testing`, `png` | Transformam telas em imagens, para o simulador e os testes; nunca no aplicativo. |
| `osmpbf`, `rayon`, `zstd` | Leem os extratos do OpenStreetMap e compactam os dados, apenas no gerador. |

## Licença

O código está sob a [licença MIT](../LICENSE). Os componentes com que o aplicativo é construído, a começar pelo Slint, estão listados em [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md). Os dados de ruas estão sob a Open Database License.

---

Desenvolvido com o modelo Claude Fable 5.2 (esforço máximo, ultracode).
