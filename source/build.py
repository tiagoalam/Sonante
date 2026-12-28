#!/usr/bin/env python3
"""Builds the Sonante site from one bilingual source.

  python3 source/build.py            in the gh-pages branch: rewrites the pages in the branch root
                                     (English at /, Portuguese at /pt/)
  python3 build.py --preview         next to an img/ folder: dist/ and a one-page preview/

Needs Python 3 and Pillow (to read image sizes).

Text lives here as t("English", "Português"). Do not edit the generated files.
"""
import html, pathlib, shutil, sys

ROOT = pathlib.Path(__file__).resolve().parent
LOCAL = "--preview" in sys.argv
IMG = ROOT / "img" if LOCAL else ROOT.parent / "img"
OUT = ROOT / "dist" if LOCAL else ROOT.parent
GH = "https://github.com/tiagoalam/Sonante"
MAIL = "sonanteplayer@gmail.com"
PLAY = "https://play.google.com/store/apps/details?id=org.sonante.remote"
CMD = "curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh"
PAGES = ["home", "features", "device", "sound", "phone", "install", "help"]
L, PREVIEW = "en", False


def t(en, pt):
    return pt if L == "pt" else en


def href(page):
    if PREVIEW:
        return f"#{L}-{page}"
    return "index.html" if page == "home" else f"{page}.html"


def img(name, alt, eager=False):
    from PIL import Image
    w, h = Image.open(IMG / f"{name}.webp").size
    base = "img/" if PREVIEW or L == "en" else "../img/"
    lazy = "" if eager else ' loading="lazy"'
    return f'<img src="{base}{name}.webp" width="{w}" height="{h}"{lazy} alt="{html.escape(alt)}">'


def shot(name, alt, cap="", cls=""):
    c = f"<figcaption>{cap}</figcaption>" if cap else ""
    return f'<figure><div class="shot {cls}">{img(name, alt)}</div>{c}</figure>'


def phone(name, alt, cap="", eager=False):
    c = f"<figcaption>{cap}</figcaption>" if cap else ""
    return f'<figure><div class="ph">{img(name, alt, eager)}</div>{c}</figure>'


def screen(name, alt, eager=False):
    return f'<div class="scr">{img(name, alt, eager)}</div>'


def band(body, cls=""):
    return f'<section class="b {cls}"><div class="in">{body}</div></section>'


def head(h, p):
    return f'<div class="head"><h2>{h}</h2><p>{p}</p></div>'


def cards(items, cls="c3"):
    return f'<div class="{cls}">' + "".join(f"<div><h3>{a}</h3><p>{b}</p></div>" for a, b in items) + "</div>"


def top(h, p, extra=""):
    return f'<section class="b blue ptop"><div class="in"><h1>{h}</h1><p>{p}</p>{extra}</div></section>'


def cmd(c):
    return f'<div class="cmd"><code>{html.escape(c)}</code><button type="button" class="copy" data-done="{t("Copied", "Copiado")}">{t("Copy", "Copiar")}</button></div>'


def table(cols, rows):
    h = "".join(f"<th>{c}</th>" for c in cols)
    b = "".join(
        "<tr><th scope='row'>" + r[0] + "</th>"
        + "".join(f'<td data-l="{html.escape(cols[i + 1])}">{c}</td>' for i, c in enumerate(r[1:])) + "</tr>"
        for r in rows)
    return f'<table class="stack"><thead><tr>{h}</tr></thead><tbody>{b}</tbody></table>'


def beta():
    return '<span class="beta">beta</span>'


# ---------------------------------------------------------------- pages

def home():
    hero = f'''<section class="b hero"><div class="in"><div class="t"><h1>{t("Put your collection on.", "Ponha a sua coleção para tocar.")}</h1>
<p>{t("Sonante brings your files, Plex, Jellyfin and Navidrome into one player for Linux, with direct output to your DAC. Use it at your computer, on a screen by the stereo or from your phone.",
      "O Sonante reúne seus arquivos, Plex, Jellyfin e Navidrome em um player para Linux, com saída direta para o DAC. Use no computador, na tela do aparelho de som ou pelo celular.")}</p>
<div class="row"><a class="btn" href="{href("install")}">{t("Install on Linux", "Instalar no Linux")}</a><a class="btn o" href="{href("features")}">{t("See every feature", "Ver todos os recursos")}</a></div>
<p class="s">{t("Free and open source, for x86_64 and ARM64. In beta until version 1.0.", "Gratuito e de código aberto, para x86_64 e ARM64. Em beta até a versão 1.0.")}</p></div>
<div class="stage">{screen("app-player", t("Sonante on a stereo screen, playing an album", "Sonante na tela de um aparelho de som, tocando um álbum"), True)}{phone("ph-player", t("The same album on the phone", "O mesmo álbum no celular"), eager=True)}</div></div></section>'''

    music = band(
        head(t("All your music, wherever it is stored.", "Toda a sua música, esteja onde estiver."),
             t("Albums on this computer, on a network folder or on your own server open the same way. One search looks through every source you turn on.",
               "Discos neste computador, em uma pasta de rede ou no seu servidor abrem do mesmo jeito. Uma só busca procura em todas as fontes que você ligar."))
        + f'<ul class="src"><li>{t("Local and network folders", "Pastas locais e de rede")}</li><li>Plex</li><li>Jellyfin</li><li>Navidrome</li><li>{t("Internet radio", "Rádio pela internet")}</li></ul>'
        + shot("wall", t("A wall of album covers in Sonante", "Parede de capas de álbuns no Sonante"))
        + '<div class="mt">' + cards([
            (t("Find it your way", "Ache do seu jeito"),
             t("Browse by album, artist, year or genre. In local music you can also filter by format and resolution, and search by composer.",
               "Navegue por álbum, artista, ano ou gênero. Na música local, também dá para filtrar por formato e resolução e buscar pelo compositor.")),
            (t("Find what you forgot", "Reencontre o que esqueceu"),
             t("Explore suggests albums you own and have not heard in a while. It works from your own history, with no recommendation service.",
               "O Explorar sugere discos que você tem e não ouve há tempo. Ele usa o seu próprio histórico, sem serviço de recomendação.")),
            (t("Your files stay yours", "Seus arquivos continuam seus"),
             t("Sonante reads your folders and leaves the files as they are. Tags change only after you see and confirm the edit.",
               "O Sonante lê suas pastas e deixa os arquivos como estão. As tags só mudam depois que você vê e confirma a edição.")),
        ]) + "</div>", "cream")

    use = band(
        head(t("At the desk, by the stereo, on the sofa.", "Na mesa, na estante e no sofá."),
             t("It is the same program and the same collection. Choose the interface that suits the place, and keep the phone as the remote. The sound always comes from the machine running Sonante.",
               "É o mesmo programa e a mesma coleção. Escolha a interface que combina com o lugar e deixe o celular como controle. O som sai sempre da máquina em que o Sonante está rodando."))
        + f'''<div class="use"><div>{screen("desk", t("Desktop interface with the album grid", "Interface Desktop com a grade de álbuns"))}<h3>Desktop</h3><p>{t("A full window for mouse and keyboard, with menus, filters and shortcuts.", "Uma janela completa para mouse e teclado, com menus, filtros e atalhos.")}</p></div>
<div>{screen("app-vu", t("Appliance interface with analog meters", "Interface Appliance com medidores analógicos"))}<h3>Appliance</h3><p>{t("Large text and controls for a screen seen from across the room.", "Letras e botões grandes para uma tela vista de longe.")} <a href="{href("device")}">{t("Build a dedicated device", "Monte um aparelho dedicado")}</a></p></div>
<div>{phone("ph-home", t("Sonante Remote on a phone", "Sonante Remote no celular"))}<h3>Remote{beta()}</h3><p>{t("In the browser or the Android app.", "No navegador ou no app Android.")} <a href="{href("phone")}">{t("See it", "Conheça")}</a></p></div></div>''')

    albums = band(
        f'''<div class="two w"><div><h2>{t("An hour to listen? Take whole albums.", "Tem uma hora? Ouça discos inteiros.")}</h2>
<p>{t("Listening sessions pick complete albums from your collection for about 30, 60 or 90 minutes. Swap one, change the order, save the session and pick it up later.",
      "As sessões de escuta escolhem discos completos da sua coleção para cerca de 30, 60 ou 90 minutos. Troque um, mude a ordem, salve e retome depois.")}{beta()}</p></div>{shot("sessions", t("A listening session with whole albums", "Sessão de escuta com discos inteiros"))}</div>
<div class="two w mt"><div><h2>{t("Two editions. The same moment.", "Duas edições. O mesmo trecho.")}</h2>
<p>{t("Own the original and the remaster? Sonante lines up the same song from both, matches the level and lets you switch without stopping.",
      "Tem o original e o remaster? O Sonante alinha a mesma música das duas edições, iguala o nível e deixa você alternar sem parar.")}{beta()}</p></div>{shot("ab", t("Comparing two editions of an album", "Comparação entre duas edições de um álbum"))}</div>
<p class="s mt">{t("Listening sessions and Compare versions work with Local, Plex, Jellyfin and Navidrome. Switching without stopping (continuous A/B) is for Local and Plex.",
                  "Sessões de escuta e Comparar versões funcionam com Local, Plex, Jellyfin e Navidrome. A troca sem parar (A/B contínuo) vale para Local e Plex.")}</p>''', "coral")

    sound = band(
        head(t("See the path your sound takes.", "Veja por onde o seu som passa."),
             t("Now Playing shows each step and the format reported by the audio engine. You decide how much of the system stays in the way.",
               "A tela Em reprodução mostra cada etapa e o formato informado pelo motor de áudio. Você decide quanto do sistema fica no caminho."))
        + shot("path", t("Signal path from Sonante to the output", "Caminho do sinal do Sonante até a saída"), cls="strip")
        + '<div class="mt">' + cards([
            (t("Shared", "Compartilhado"), t("Plays alongside your other programs. The easiest way to start.", "Toca junto com os outros programas. O jeito mais fácil de começar.")),
            ("Direct", t("Talks to the DAC you choose, without the system mixer. Volume stays on your equipment.", "Fala com o DAC que você escolher, sem o misturador do sistema. O volume fica no equipamento.")),
            (t("Equalizer", "Equalizador"), t("Up to 10 points on a curve, ready-made presets and your own.", "Até 10 pontos em uma curva, presets prontos e os seus.")),
        ]) + f'</div><p class="mt">{t("A <b>Bit-perfect</b> badge lights up only under conditions we measured.", "O selo <b>Bit-perfect</b> só acende nas condições que medimos.")} <a href="{href("sound")}">{t("Read exactly which ones", "Veja exatamente quais")}</a></p>')

    hp = band(
        f'''<div class="two w"><div><h2>{t("Tuned for your headphones, and for you.", "Ajustado ao seu fone e ao seu gosto.")}</h2>
<p>{t("Find your model and start from a published measurement. Then add your taste: more body, softer treble, a setting for late nights.",
      "Ache o seu modelo e parta de uma medição publicada. Depois some o seu gosto: mais corpo, agudos mais suaves, um ajuste para a noite.")}</p>
<p>{t("Compare any two tunings at the same estimated volume, or take the blind test and find out which one you really prefer.",
      "Compare dois ajustes no mesmo volume estimado, ou faça o teste às cegas e descubra de qual você gosta de verdade.")}</p></div>{shot("phones", t("Headphone tuning screen", "Tela de ajuste do fone"))}</div>''', "blue")

    looks = band(
        head(t("Dress it up for the music.", "Uma cara para cada disco."),
             t("Five Now Playing layouts, ten meters, synced lyrics and six themes. Scroll to see the layouts.",
               "Cinco apresentações para a música em reprodução, dez medidores, letras sincronizadas e seis temas. Role para ver as apresentações."))
        + '<div class="gal" tabindex="0" role="region" aria-label="' + t("Now Playing layouts", "Apresentações") + '">'
        + shot("np-poster", t("Poster", "Pôster"), t("Poster", "Pôster")) + shot("np-lyrics", "Lyrics", t("Lyrics", "Letras")) + shot("np-sleeve", "Sleeve", t("Sleeve", "Encarte")) + shot("np-audiophile", "Audiophile", t("Audiophile", "Audiófilo")) + "</div>"
        + '<div class="met mt">' + "".join(img(f"m{i}", t("Meter", "Medidor") + f" {i + 1}") for i in range(10)) + "</div>")

    trust = band(
        head(t("No account. No ads. No telemetry.", "Sem conta. Sem anúncios. Sem telemetria."),
             t("Sonante needs no account of its own and does not track how you use it. Your history, favorites and playlists stay on your computer.",
               "O Sonante não pede conta própria e não acompanha o que você faz. Histórico, favoritos e playlists ficam no seu computador."))
        + cards([
            (t("Works offline", "Funciona sem internet"),
             t("Local files play without a connection. Missing covers, online lyrics and the new-version notice use the internet, are on by default and can be turned off.",
               "Arquivos locais tocam sem conexão. Capas ausentes, letras online e aviso de versão nova usam a internet, vêm ligados e podem ser desligados.")),
            (t("Nothing starts by itself", "Nada toca sozinho"),
             t("Reopen Sonante and the queue is back, waiting for you to press play.", "Reabra o Sonante e a fila está de volta, à espera do seu toque.")),
            (t("Keep what you built", "Guarde o que você construiu"),
             t("One backup file holds favorites, playlists, collections, history and tunings. Music and passwords stay out.",
               "Um arquivo de backup guarda favoritos, playlists, coleções, histórico e ajustes. Música e senhas ficam de fora.")),
        ]) + f'<p class="mt"><a href="{href("help")}">{t("See everything that uses the internet", "Veja tudo o que usa a internet")}</a></p>', "cream")

    inst = band(
        f'''<h2>{t("Ready to press play?", "Vamos ouvir?")}</h2>{cmd(CMD)}
<p class="mt">{t("Debian 13, Ubuntu, Linux Mint, Fedora, Arch, Manjaro and CachyOS. The installer checks the package and asks before installing.",
                "Debian 13, Ubuntu, Linux Mint, Fedora, Arch, Manjaro e CachyOS. O instalador confere o pacote e pergunta antes de instalar.")}</p>
<div class="row"><a class="btn" href="{href("install")}">{t("Requirements and packages", "Requisitos e pacotes")}</a><a class="btn o" href="{GH}">{t("Source code on GitHub", "Código no GitHub")}</a></div>''', "gold")
    return hero + music + use + albums + sound + hp + looks + trust + inst


def features():
    groups = [
        ("sources", t("Where your music lives", "Onde está a sua música"), "", [
            (t("Local and network folders", "Pastas locais e de rede"), t("One or more folders in a single catalog. Network shares need to be mounted in the system.", "Uma ou mais pastas em um só catálogo. Pastas de rede precisam estar montadas no sistema."), t("New music appears when you ask Sonante to update the folder.", "Música nova aparece quando você pede para atualizar a pasta.")),
            ("Plex", t("Sign in through the browser, pick the server and library, and play the original file. Includes Plex collections and mixes by library, decade or style.", "Entre pelo navegador, escolha servidor e biblioteca e toque o arquivo original. Inclui as coleções do Plex e mixes por biblioteca, década ou estilo."), ""),
            ("Jellyfin", t("Browse, search, play, favorite, and use its music in playlists and personal collections. The password is used once and not stored.", "Navegue, busque, toque, favorite e use a música em playlists e coleções pessoais. A senha é usada uma vez e não fica guardada."), ""),
            (t("Navidrome and other Subsonic servers", "Navidrome e outros servidores Subsonic"), t("Connect with user and password or an OpenSubsonic key. In the program this source is called Subsonic.", "Conecte com usuário e senha ou chave OpenSubsonic. No programa, esta fonte se chama Subsonic."), ""),
            (t("Internet radio", "Rádio pela internet"), t("Search stations by name, country and genre, save favorites or type an address.", "Busque emissoras por nome, país e gênero, guarde favoritas ou digite um endereço."), t("Uses the community Radio Browser directory.", "Usa o diretório comunitário Radio Browser.")),
            (t("Receive from other apps", "Receber de outros apps"), t("As a UPnP/DLNA receiver, Sonante plays what another app on your network sends.", "Como receptor UPnP/DLNA, o Sonante toca o que outro app da sua rede enviar."), t("Off by default.", "Vem desligado.")),
        ]),
        ("browse", t("Finding what to play", "Achar o que ouvir"), "cream", [
            (t("Four ways to see your albums", "Quatro jeitos de ver os álbuns"), t("Grid, carousel, list with covers or detailed list, with three cover sizes.", "Grade, carrossel, lista com capas ou lista detalhada, com três tamanhos de capa."), ""),
            (t("Search everything", "Busca em tudo"), t("Albums, artists and tracks from every connected source, one shortcut away: Ctrl+K.", "Álbuns, artistas e faixas de todas as fontes ligadas, a um atalho: Ctrl+K."), t("Composers: local music, on the computer.", "Compositores: música local, no computador.")),
            (t("Format and resolution filters", "Filtros de formato e resolução"), t("Show only FLAC, only 24-bit or only a sample rate.", "Mostre só FLAC, só 24 bits ou só uma taxa de amostragem."), t("Local music.", "Música local.")),
            (t("Explore", "Explorar"), t("Suggestions from your own collection and history: albums, artists, a genre, and what you have not heard in a while.", "Sugestões da sua coleção e do seu histórico: álbuns, artistas, um gênero e o que você não ouve há tempo."), ""),
            (t("Forgotten records", "Esquecidos"), t("Records you last played more than 90 days ago, and records with no play recorded since the history started.", "Discos ouvidos há mais de 90 dias e discos sem reprodução registrada desde que o histórico começou."), t("In Explore. Needs the listening history on.", "No Explorar. Precisa do histórico ligado.")),
            (t("Record sleeve", "Ficha do disco"), t("Label, original year, conductor, musicians, producer and lyricist on the album screen, when the files carry them. Click a name to see other records with it.", "Gravadora, ano original, regência, músicos, produção e letra na tela do álbum, quando os arquivos trazem. Clique num nome para ver outros discos com ele."), t("Local music.", "Música local.")),
            (t("Listening sessions", "Sessões de escuta") + beta(), t("Up to six whole albums for about 30, 60 or 90 minutes.", "Até seis discos inteiros para cerca de 30, 60 ou 90 minutos."), t("Local, Plex, Jellyfin and Navidrome.", "Local, Plex, Jellyfin e Navidrome.")),
            (t("Compare versions", "Comparar versões") + beta(), t("Finds different editions of an album in the same source and lets you switch between them at the same moment and level.", "Encontra edições diferentes de um álbum na mesma fonte e alterna entre elas no mesmo trecho e nível."), t("Local, Plex, Jellyfin and Navidrome. Continuous A/B: Local and Plex, on Shared output.", "Local, Plex, Jellyfin e Navidrome. A/B contínuo: Local e Plex, na saída Compartilhada.")),
        ]),
        ("collect", t("Making it your collection", "Fazer dela a sua coleção"), "blue", [
            (t("Personal collections", "Coleções pessoais"), t("Group albums by mood, person or occasion, mixing local music with Plex, Jellyfin and Navidrome.", "Agrupe álbuns por clima, pessoa ou ocasião, misturando música local, Plex, Jellyfin e Navidrome."), ""),
            (t("Playlists", "Playlists"), t("Create, reorder and shuffle lists with tracks from different sources. Import and export M3U for local files.", "Crie, reordene e embaralhe listas com faixas de fontes diferentes. Importe e exporte M3U de arquivos locais."), ""),
            (t("Smart playlists", "Playlists inteligentes"), t("Set rules by genre, artist, year, date added or favorites, and see the result before saving.", "Defina regras por gênero, artista, ano, data de entrada ou favoritos e veja o resultado antes de salvar."), t("Local, Plex, Jellyfin and Navidrome.", "Local, Plex, Jellyfin e Navidrome.")),
            (t("Favorites", "Favoritos"), t("Your favorite albums, by source. They stay in Sonante and nothing is written to your servers.", "Seus álbuns favoritos, por fonte. Ficam no Sonante e nada é escrito nos servidores."), ""),
            (t("Listening activity", "Atividade musical"), t("Recent tracks, plays by day, month and year, and your most played albums. You can pause it or erase it.", "Faixas recentes, reproduções por dia, mês e ano e os álbuns mais tocados. Dá para pausar ou apagar."), t("Stays on your computer.", "Fica no seu computador.")),
            (t("Last.fm and ListenBrainz", "Last.fm e ListenBrainz"), t("Scrobbling, if you want it.", "Scrobbling, se você quiser."), t("Off by default. Last.fm needs your own application key.", "Vem desligado. O Last.fm pede a sua própria chave de aplicativo.")),
            (t("Backup", "Backup"), t("Favorites, playlists, collections, history, tunings, stations and preferences in one file, with undo for the last restore.", "Favoritos, playlists, coleções, histórico, ajustes, rádios e preferências em um arquivo, com desfazer da última restauração."), t("The file is not encrypted. Music and passwords are left out.", "O arquivo não é criptografado. Música e senhas ficam de fora.")),
        ]),
        ("care", t("Looking after your files", "Cuidar dos arquivos"), "", [
            (t("Album diagnosis", "Diagnóstico do álbum"), t("Library Doctor shows why an album looks split or wrong, with the evidence. It only reads.", "O Library Doctor mostra por que um álbum aparece dividido ou errado, com a evidência. Ele só lê."), t("Local music.", "Música local.")),
            (t("Copy diagnostics", "Copiar diagnóstico"), t("Copies system, engines, audio mode and output and the state of your sources, to paste in a report. No paths, user names, addresses or passwords.", "Copia sistema, motores, modo e saída de áudio e o estado das fontes, para colar num relato. Sem caminhos, nomes de usuário, endereços nem senhas."), ""),
            (t("Album and track tags", "Tags de álbum e faixa"), t("Edit album, album artist, date and genre for a whole album, with optional MusicBrainz lookup, a preview and a result per file. For a single track, edit title, artist, track and disc numbers.", "Edite álbum, artista do álbum, data e gênero do álbum inteiro, com consulta opcional ao MusicBrainz, prévia e resultado por arquivo. Numa faixa só, edite título, artista e números de faixa e disco."), t("Local FLAC. CUE and SACD tracks are not edited.", "FLAC local. Faixas de CUE e SACD não são editadas.")),
            (t("CUE and multi-disc albums", "CUE e álbuns com vários discos"), t("A single file with a CUE sheet becomes separate tracks. Numbered discs stay in order.", "Um arquivo único com CUE vira faixas separadas. Discos numerados ficam em ordem."), ""),
            (t("Missing covers and files", "Capas e arquivos ausentes"), t("Finds covers that are missing and lists files that are gone, so you can remove them from the catalog. If a music folder was renamed or moved, point to its new place and keep favorites and playlists.", "Procura capas que faltam e lista arquivos que sumiram, para você tirá-los do catálogo. Se uma pasta de música mudou de nome ou de lugar, aponte o novo caminho e mantenha favoritos e playlists."), t("Cover search uses the internet and can be turned off.", "A busca de capas usa a internet e pode ser desligada.")),
        ]),
        ("play", t("While it plays", "Enquanto toca"), "coral", [
            (t("Five layouts", "Cinco apresentações"), t("Audiophile, Psycho, Sleeve, Poster and Lyrics, on keys 1 to 5.", "Audiófilo, Psico, Encarte, Pôster e Letras, nas teclas 1 a 5."), "Desktop."),
            (t("Meters and visualizers", "Medidores e visualizadores"), t("Ten meters, spectrum and orbit views driven by the real signal. On the computer, Psycho has four scenes drawn with the colors of the cover: Kaleidoscope, Tunnel, Oil and Mandala.", "Dez medidores, espectro e órbita movidos pelo sinal real. No computador, o Psico tem quatro cenas desenhadas com as cores da capa: Caleidoscópio, Túnel, Óleo e Mandala."), t("Off for DSD in Direct.", "Desligados para DSD em Direct.")),
            (t("Lyrics", "Letras"), t("Synced or plain, from an .lrc file beside the music or from LRCLIB. They show on the computer and on the phone.", "Sincronizadas ou não, de um arquivo .lrc junto da música ou do LRCLIB. Aparecem no computador e no celular."), t("Online search can be turned off.", "A busca online pode ser desligada.")),
            (t("A queue that remembers", "Uma fila que lembra"), t("Reorder, filter and insert next. It comes back when you reopen, without playing.", "Reordene, filtre e insira a seguir. Ela volta ao reabrir, sem tocar."), ""),
            (t("Screen stays on", "Tela acesa"), t("The screen can stay on while music plays.", "A tela pode ficar ligada enquanto a música toca."), t("On in the Appliance, off in Desktop.", "Vem ligado no Appliance e desligado no Desktop.")),
            (t("Sleep timer", "Temporizador"), t("Stops the music in 15, 30 or 60 minutes and keeps the queue.", "Para a música em 15, 30 ou 60 minutos e mantém a fila."), t("Desktop, Appliance and phone.", "Desktop, Appliance e celular.")),
            (t("Second window and media keys", "Segunda janela e teclas de mídia"), t("Send Now Playing to another monitor and control Sonante from the keyboard or system panel.", "Leve a tela de reprodução para outro monitor e controle pelo teclado ou painel do sistema."), ""),
        ]),
        ("style", t("Making yourself at home", "Deixar com a sua cara"), "cream", [
            (t("Six themes", "Seis temas"), t("Dark, Light, Cyber, Summer, Zen and Nocturne.", "Escuro, Claro, Cyber, Verão, Zen e Noturno."), ""),
            (t("English and Portuguese", "Português e inglês"), t("The interface comes in English and Brazilian Portuguese.", "A interface vem em português do Brasil e em inglês."), ""),
            (t("Opens with the system", "Abre com o sistema"), t("Sonante can be ready when the computer starts, without playing anything.", "O Sonante pode estar pronto quando o computador liga, sem tocar nada."), t("Off by default.", "Vem desligado.")),
            (t("Six-step start", "Começo em seis passos"), t("Language, look, interface, output, sources and folders. You can change all of it later.", "Idioma, aparência, interface, saída, fontes e pastas. Tudo pode ser mudado depois."), ""),
        ]),
    ]
    jump = '<div class="jump">' + "".join(f'<a href="#{L}-f-{k}" data-in>{n}</a>' for k, n, _, _ in groups) + "</div>"
    pics = {
        "sources": shot("album", t("An album page", "Página de um álbum")),
        "browse": shot("search", t("Search across sources", "Busca nas fontes")),
        "collect": shot("collection", t("A personal collection called Rainy Nights", "Coleção pessoal chamada Rainy Nights")),
        "play": shot("np-lyrics", t("Synced lyrics", "Letras sincronizadas")),
        "style": '<div class="mid">' + shot("themes", t("Theme choices", "Escolha de temas")) + "</div>",
    }
    out = top(t("Everything Sonante does.", "Tudo o que o Sonante faz."),
              t("Grouped by what you want to do. When a feature depends on a source or is still in beta, it says so.",
                "Agrupado pelo que você quer fazer. Quando um recurso depende da fonte ou ainda está em beta, está escrito."), jump)
    for k, n, cls, items in groups:
        dl = '<dl class="dl">' + "".join(f"<div><dt>{a}</dt><dd>{b}{f'<small>{c}</small>' if c else ''}</dd></div>" for a, b, c in items) + "</dl>"
        pic = f'<div class="mt">{pics[k]}</div>' if k in pics else ""
        out += f'<section class="b {cls}" id="{L}-f-{k}"><div class="in"><h2>{n}</h2><div class="mt">{dl}</div>{pic}</div></section>'
    return out + band(f'<div class="two"><div><h2>{t("Sound, DAC and headphones have their own page.", "Som, DAC e fones têm página própria.")}</h2></div><div class="row"><a class="btn" href="{href("sound")}">{t("Sound and DAC", "Som e DAC")}</a><a class="btn o" href="{href("phone")}">{t("Phone remote", "Controle pelo celular")}</a></div></div>', "gold")


def device():
    return top(t("Turn a small board into your stereo’s player.", "Faça de uma placa pequena o player do seu som."),
               t("Connect an ARM64 board to your DAC, add a screen if you like, and keep the phone in your hand. We test Sonante on an Orange Pi 5 with Debian 13.",
                 "Ligue uma placa ARM64 ao DAC, some uma tela se quiser e fique com o celular na mão. Testamos o Sonante em um Orange Pi 5 com Debian 13.")) \
        + band(f'<div class="two w"><div><h2>{t("Made to be seen from across the room.", "Feito para ver de longe.")}</h2><p>{t("The Appliance interface has four areas and up to six shortcuts of your choice. It shares the library, search, playlists, equalizer and settings with Desktop.", "A interface Appliance tem quatro áreas e até seis atalhos à sua escolha. Ela divide com o Desktop a biblioteca, a busca, as playlists, o equalizador e as preferências.")}</p><p>{t("The home screen shows what was added recently, one tab per source. Volume, mute and the sleep timer are on the player. In Direct, volume is on your equipment.", "O início mostra o que entrou há pouco, com uma aba por fonte. Volume, mudo e temporizador ficam no player. Em Direct, o volume fica no equipamento.")}</p></div>{screen("app-home", t("Appliance home", "Início do Appliance"))}</div>') \
        + band(f'<h2>{t("Five views for the player.", "Cinco visões para o player.")}</h2><p class="mt" style="margin-top:14px">{t("Change them on the screen or from the phone.", "Troque na própria tela ou pelo celular.")}</p><div class="gal mt" tabindex="0" role="region" aria-label="{t("Appliance views", "Visões do Appliance")}">'
               + shot("app-vu", t("Analog VU", "VU analógico"), t("Analog VU", "VU analógico")) + shot("app-player", t("Cover", "Capa"), t("Cover", "Capa")) + shot("app-lyrics", t("Lyrics", "Letras"), t("Lyrics", "Letras"))
               + shot("app-spectrum", t("Spectrum", "Espectro"), t("Spectrum", "Espectro")) + shot("app-tech", t("Technical information", "Informações técnicas"), t("Technical information", "Informações técnicas")) + "</div>", "cream") \
        + band(f'<h2>{t("From the box to the first album.", "Da caixa ao primeiro disco.")}</h2><ol class="steps mt">'
               f'<li><div><h3>{t("Prepare the system", "Prepare o sistema")}</h3><p>{t("Install Debian 13 with a graphical desktop on the ARM64 board and connect the DAC. Prefer a USB 3 port.", "Instale o Debian 13 com ambiente gráfico na placa ARM64 e ligue o DAC. Prefira uma porta USB 3.")}</p></div></li>'
               f'<li><div><h3>{t("Install Sonante", "Instale o Sonante")}</h3>{cmd(CMD)}</div></li>'
               f'<li><div><h3>{t("Choose Appliance and your music", "Escolha o Appliance e a sua música")}</h3><p>{t("The welcome wizard asks for the interface, the output and the sources. For this step you need a screen and a mouse or keyboard.", "O assistente pergunta a interface, a saída e as fontes. Para esta etapa você precisa de tela e de mouse ou teclado.")}</p></div></li>'
               f'<li><div><h3>{t("Pair the phone", "Pareie o celular")}</h3><p>{t("Turn on Sonante Remote in Preferences, Network &amp; Services, and generate a code. On the Appliance, a paired phone stays paired until you revoke it.", "Ligue o Sonante Remote em Preferências, Rede e serviços, e gere um código. No Appliance, o celular pareado continua assim até você revogar.")}</p></div></li>'
               f'<li><div><h3>{t("Let it start on its own", "Deixe ligar sozinho")}</h3><p>{t("A script from the source code signs one user in without a password and opens the Appliance when the board starts. Anyone who turns it on can see that account’s files. You can undo it.", "Um script do código-fonte entra com um usuário sem pedir senha e abre o Appliance quando a placa liga. Quem ligar o aparelho vê os arquivos dessa conta. Dá para desfazer.")} <a href="{GH}/blob/main/docs/APPLIANCE_SETUP.md">{t("Read the guide", "Leia o guia")}</a></p></div></li></ol>', "blue") \
        + band(f'<div class="two"><div><h2>{t("Turn it off from the sofa.", "Desligue do sofá.")}</h2><p>{t("If you allow it, the phone can shut down or restart the device, with confirmation. Any paired phone can do it.", "Se você permitir, o celular desliga ou reinicia o aparelho, com confirmação. Qualquer celular pareado pode fazer isso.")}</p></div><div><h2>{t("Comes back by itself.", "Volta sozinho.")}</h2><p>{t("If Sonante crashes on the Appliance, installed from a package, it opens again, up to three times. The queue returns stopped.", "Se o Sonante cair no Appliance instalado por pacote, ele reabre, até três vezes. A fila volta parada.")}</p></div><div><h2>{t("Waits for the network.", "Espera a rede.")}</h2><p>{t("When it starts with the system, Sonante waits up to two minutes for network folders. If none answered, the audio engine starts when one comes back. If only some answered, open it again to include the others.", "Quando abre com o sistema, o Sonante espera até dois minutos pelas pastas de rede. Se nenhuma respondeu, o motor de áudio liga quando uma voltar. Se só algumas responderam, abra de novo para incluir as outras.")}</p></div></div>', "gold")


def sound():
    return top(t("From the file to the DAC, in plain view.", "Do arquivo ao DAC, às claras."),
               t("Three outputs, a visible signal path and a badge that needs to be earned. Here is what each one does, and what it does not.",
                 "Três saídas, o caminho do sinal na tela e um selo que precisa ser merecido. Veja o que cada um faz e o que não faz.")) \
        + band(f'<h2>{t("Three ways out.", "Três saídas.")}</h2><div class="mt">' + table(
            ["", t("Shared", "Compartilhado"), "Direct", t("Equalizer", "Equalizador")], [
                [t("Best for", "Serve para"), t("Everyday listening", "O dia a dia"), t("A DAC used only by Sonante", "Um DAC só para o Sonante"), t("Headphones and taste", "Fones e gosto pessoal")],
                [t("Other programs", "Outros programas"), t("Play together", "Tocam junto"), t("May go silent", "Podem ficar sem som"), t("Play together", "Tocam junto")],
                [t("Format", "Formato"), t("The system may convert it", "O sistema pode converter"), t("Tries the file’s own. If the device refuses, it is converted, and the signal path shows the output", "Tenta o do arquivo. Se o aparelho recusar, é convertido, e o caminho do sinal mostra a saída"), t("Always 48 kHz, stereo", "Sempre 48 kHz, estéreo")],
                [t("Volume", "Volume"), t("In Sonante", "No Sonante"), t("On your equipment", "No equipamento"), t("In Sonante", "No Sonante")],
                [t("Needs", "Precisa de"), "ALSA", t("A free ALSA device", "Um dispositivo ALSA livre"), "PipeWire"],
            ]) + "</div>" + f'<p class="mt">{t("You can change the output and the DAC on the computer or on the phone. Before switching to Direct, Sonante asks you to lower the volume on your equipment.", "Dá para trocar a saída e o DAC no computador ou no celular. Antes de passar para Direct, o Sonante pede que você baixe o volume do equipamento.")}</p>') \
        + band(f'''<div class="two"><div><h2>{t("When the <span class=nw>Bit-perfect</span> badge appears.", "Quando o selo <span class=nw>Bit-perfect</span> aparece.")}</h2>
<p>{t("All of this must be true for the track that is playing. The rule covers the path up to the USB output, not what the DAC does inside.",
      "Tudo isto precisa ser verdade para a faixa que toca. A regra cobre o caminho até a saída USB, não o que o DAC faz por dentro.")}</p>
<p>{t("No badge does not mean the sound was changed. It means we cannot confirm it.", "A falta do selo não quer dizer que o som foi alterado. Quer dizer que não podemos confirmar.")}</p>
<p>{t("We measured one x86_64 computer and one Orange Pi 5.", "Medimos um computador x86_64 e um Orange Pi 5.")} {t("With Subsonic, only the computer.", "Com Subsonic, só o computador.")} <a href="{GH}/blob/main/docs/audio-digital-validation.md">{t("See the evidence", "Veja as evidências")}</a></p></div>
<ul class="chk"><li>{t("Output set to Direct", "Saída em Direct")}</li><li>{t("A stereo FLAC file, from your local library or from Plex, Jellyfin or a Subsonic server", "Arquivo FLAC estéreo, da biblioteca local ou de Plex, Jellyfin ou um servidor Subsonic")}</li><li>{t("16-bit at 44.1 or 48 kHz, or 24-bit from 44.1 to 192 kHz", "16 bits a 44,1 ou 48 kHz, ou 24 bits de 44,1 a 192 kHz")}</li><li>{t("From a server, only 16/44.1, 24/96 and 24/192. The phone shows the badge when the computer does", "Vindo de servidor, só 16/44,1, 24/96 e 24/192. O celular mostra o selo quando o computador mostra")}</li><li>{t("A USB DAC on an xHCI controller, usually a USB 3 port", "DAC USB em controlador xHCI, em geral uma porta USB 3")}</li><li>{t("Output opened as S32_LE at the file’s rate", "Saída aberta em S32_LE na taxa do arquivo")}</li><li>{t("Volume at 100 and not muted", "Volume em 100 e sem mudo")}</li><li>{t("No ReplayGain, crossfade or MixRamp", "Sem ReplayGain, crossfade ou MixRamp")}</li></ul></div>''', "cream") \
        + band(head(t("An equalizer you can see.", "Um equalizador que você enxerga."), t("Drag up to 10 points, start from a preset or import your own. Sonante lowers the level to avoid distortion. It runs on the Shared output.", "Arraste até 10 pontos, comece por um preset ou importe o seu. O Sonante baixa o nível para evitar distorção. Funciona na saída Compartilhada.")) + shot("eq", t("Equalizer curve", "Curva do equalizador")), "blue") \
        + band(f'''<div class="two w"><div><h2>{t("Your headphones, by model.", "Seu fone, pelo modelo.")}</h2><p>{t("Measurements come from the AutoEq project. The search happens on your computer; the file is downloaded from GitHub only after you agree.", "As medições vêm do projeto AutoEq. A busca acontece no seu computador; o arquivo só é baixado do GitHub depois que você concorda.")}</p>
<p>{t("Not listed? Adjust by taste or import a ParametricEQ.txt file. Keep several tunings for each pair.", "Não achou o seu? Ajuste pelo gosto ou importe um arquivo ParametricEQ.txt. Guarde vários ajustes para cada fone.")}</p></div>{shot("phones", t("Headphone tuning", "Ajuste do fone"))}</div>
<div class="mt">''' + cards([
            (t("Blind test", "Teste às cegas"), t("Six rounds between two tunings, or a tuning and no EQ, using the music that is playing.", "Seis rodadas entre dois ajustes, ou entre um ajuste e sem EQ, com a música que está tocando.")),
            (t("Find my taste", "Descobrir meu gosto"), t("Choose what sounds better a few times, and Sonante builds a tuning from your answers.", "Escolha algumas vezes o que soa melhor, e o Sonante monta um ajuste com as suas respostas.")),
            (t("Back to where you were", "De volta ao que estava"), t("When you leave the comparison, your previous setting returns.", "Ao sair da comparação, o ajuste anterior volta.")),
        ]) + "</div>") \
        + band(f'<h2>{t("What it plays.", "O que ele toca.")}</h2><div class="mt">' + table(
            [t("Format", "Formato"), t("What to know", "O que saber")], [
                ["FLAC, WAV, AIFF, ALAC, WavPack", t("Played in our tests, up to 24-bit/192 kHz FLAC", "Tocados nos nossos testes, até FLAC de 24 bits/192 kHz")],
                ["MP3, AAC, Ogg Vorbis, Opus", t("Played in our tests", "Tocados nos nossos testes")],
                ["DSD (DSF, DFF)", t("Direct can send it as DoP to a compatible DAC. Otherwise it is converted to PCM", "Direct pode enviar como DoP a um DAC compatível. Nos outros casos, é convertido para PCM")],
                ["SACD ISO", t("Stereo area only. Its tracks do not go into the queue or playlists", "Só a área estéreo. As faixas não entram na fila nem em playlists")],
                ["CUE", t("One file plus CUE becomes separate tracks", "Um arquivo com CUE vira faixas separadas")],
                ["APE, WMA", t("Accepted by the library; not yet checked in our tests", "Aceitos na biblioteca; ainda não conferidos nos nossos testes")],
            ]) + "</div>", "gold")


def phone_page():
    return top(t("The whole room, from your pocket.", "O som da sala, no seu bolso."),
               t("Sonante Remote opens in the browser of any phone or tablet on your network. The Android app finds Sonante by itself and remembers your devices.",
                 "O Sonante Remote abre no navegador de qualquer celular ou tablet da sua rede. O app Android acha o Sonante sozinho e lembra os seus aparelhos."),
               f'<div class="row"><a class="btn" href="{PLAY}">{t("Get the Android app", "Baixar o app Android")}</a><span style="align-self:center">{beta()}</span></div>') \
        + band('<div class="phs">' + phone("ph-home", t("Home", "Início"), t("Start from recent albums or your own shortcuts", "Comece pelos discos recentes ou pelos seus atalhos"))
               + phone("ph-album", t("Album", "Álbum"), t("Open an album and press play", "Abra um disco e toque"))
               + phone("ph-queue", t("Queue", "Fila"), t("Reorder what comes next", "Reordene o que vem depois"))
               + phone("ph-display", t("Appliance display", "Tela do Appliance"), t("Choose what the stereo screen shows", "Escolha o que a tela do aparelho mostra")) + "</div>") \
        + band(f'''<div class="two"><div><h2>{t("On the phone", "No celular")}</h2><ul class="chk mt" style="margin-top:20px"><li>{t("Albums, artists, genres, years and local folders", "Álbuns, artistas, gêneros, anos e pastas locais")}</li><li>{t("Recently added, one tab per source", "Adicionados recentemente, uma aba por fonte")}</li><li>{t("The Bit-perfect badge, when the computer shows it", "O selo Bit-perfect, quando o computador mostra")}</li><li>{t("Lyrics, following the song when they are synced", "Letras, acompanhando a música quando são sincronizadas")}</li><li>{t("Switch the output and the DAC: Shared, equalizer or Direct", "Trocar a saída e o DAC: Compartilhado, equalizador ou Direct")}</li><li>{t("Search, Explore and radio", "Busca, Explorar e rádio")}</li><li>{t("Playback, queue, repeat and shuffle", "Reprodução, fila, repetição e modo aleatório")}</li><li>{t("Volume, when the output allows it, and sleep timer", "Volume, quando a saída permite, e temporizador")}</li><li>{t("Favorites, playlists and personal collections", "Favoritos, playlists e coleções pessoais")}</li><li>{t("Equalizer presets and bands", "Presets e bandas do equalizador")}</li><li>{t("Meter and spectrum models of the Appliance", "Modelos de medidor e de espectro do Appliance")}</li><li>{t("Shut down or restart the device, if you allow it", "Desligar ou reiniciar o aparelho, se você permitir")}</li></ul></div>
<div><h2>{t("Still on the computer", "Ainda no computador")}</h2><ul class="chk mt" style="margin-top:20px"><li>{t("Adding folders and servers", "Adicionar pastas e servidores")}</li><li>{t("Setting up headphones", "Cadastrar fones")}</li><li>{t("Smart playlists, sessions and version comparison", "Playlists inteligentes, sessões e comparação de versões")}</li><li>{t("Editing tags", "Editar tags")}</li></ul></div></div>''', "cream") \
        + band(f'<h2>{t("Pair in a minute.", "Pareie em um minuto.")}</h2><ol class="steps mt">'
               f'<li><div><h3>{t("Turn it on", "Ligue")}</h3><p>{t("On the computer: Preferences, Network &amp; Services, Enable Sonante Remote.", "No computador: Preferências, Rede e serviços, Habilitar Sonante Remote.")}</p></div></li>'
               f'<li><div><h3>{t("Generate a code", "Gere um código")}</h3><p>{t("Scan the QR code, or open the address shown and type the six digits. The code lasts two minutes.", "Leia o QR code, ou abra o endereço mostrado e digite os seis números. O código vale por dois minutos.")}</p></div></li>'
               f'<li><div><h3>{t("Play", "Toque")}</h3><p>{t("Access ends after 30 days without use on Desktop. On the Appliance it lasts until you revoke it.", "O acesso acaba após 30 dias sem uso no Desktop. No Appliance, vale até você revogar.")}</p></div></li></ol>', "blue") \
        + band(f'<div class="two"><h2>{t("Use it on a network you trust.", "Use em uma rede de confiança.")}</h2><div><p>{t("The phone talks straight to Sonante over your local network, with no cloud in between. The connection is HTTP and is not encrypted, so keep it on your home network.", "O celular fala direto com o Sonante pela rede local, sem nuvem no meio. A conexão é HTTP e não é criptografada, então mantenha o uso na rede de casa.")}</p><p>{t("The phone is only the remote. The sound comes from the machine running Sonante.", "O celular é só o controle. O som sai da máquina em que o Sonante está rodando.")}</p><p>{t("If the Wi-Fi drops, the Remote reconnects by itself.", "Se o Wi-Fi cair, o Remote reconecta sozinho.")}</p></div></div>', "coral")


def install():
    return top(t("Install Sonante.", "Instale o Sonante."),
               t("One command recognizes your system, downloads the official package, checks it and asks before installing. Run it as your normal user.",
                 "Um comando reconhece o seu sistema, baixa o pacote oficial, confere e pergunta antes de instalar. Rode com o seu usuário normal."), cmd(CMD)) \
        + band(f'<h2>{t("Supported systems.", "Sistemas aceitos.")}</h2><div class="mt">' + table(
            [t("System", "Sistema"), t("Processor", "Processador"), t("Package", "Pacote")], [
                ["Debian 13", "x86_64, ARM64", ".deb"],
                [t("Ubuntu 22.04 or newer", "Ubuntu 22.04 ou mais novo"), "x86_64", ".deb"],
                [t("Linux Mint on Ubuntu 22.04 or 24.04", "Linux Mint sobre Ubuntu 22.04 ou 24.04"), "x86_64", ".deb"],
                [t("Fedora 43 or 44", "Fedora 43 ou 44"), "x86_64", ".rpm"],
                ["Arch, Manjaro, CachyOS", "x86_64", ".pkg.tar.zst"],
            ]) + f'</div><p class="mt">{t("There is no Windows, macOS, Flatpak or AppImage version.", "Não há versão para Windows, macOS, Flatpak ou AppImage.")}</p><div class="row"><a class="btn" href="{GH}/releases/latest">{t("Download packages by hand", "Baixar os pacotes à mão")}</a><a class="btn o" href="{GH}/blob/main/docs/LINUX_GUIDE.md#system-requirements">{t("Full requirements", "Requisitos completos")}</a></div>', "cream") \
        + band(f'<div class="two"><div><h2>{t("Look before you run.", "Confira antes de rodar.")}</h2><p>{t("This checks compatibility, the version and the package without changing anything on your system. The checksum catches a damaged or swapped file; it is not a digital signature.", "Isto confere compatibilidade, versão e pacote sem mudar nada no sistema. A soma de verificação detecta arquivo corrompido ou trocado; não é uma assinatura digital.")}</p></div><div>{cmd("bash install.sh --dry-run")}</div></div>') \
        + band(f'<h2>{t("Then, your first album.", "Depois, o primeiro disco.")}</h2><ol class="steps mt">'
               f'<li><div><h3>{t("Choose the look and the interface", "Escolha a aparência e a interface")}</h3><p>{t("Desktop for the computer, Appliance for a screen by the stereo.", "Desktop para o computador, Appliance para a tela do aparelho de som.")}</p></div></li>'
               f'<li><div><h3>{t("Keep Shared if you are unsure", "Fique com Compartilhado se tiver dúvida")}</h3><p>{t("It uses the system’s normal audio. You can move to Direct later.", "Usa o áudio normal do sistema. Você pode passar para Direct depois.")}</p></div></li>'
               f'<li><div><h3>{t("Show where the music is", "Mostre onde está a música")}</h3><p>{t("Pick folders or connect Plex, Jellyfin or Navidrome.", "Escolha pastas ou conecte Plex, Jellyfin ou Navidrome.")}</p></div></li></ol>', "blue") \
        + band(f'<div class="two"><h2>{t("Add the phone.", "Traga o celular.")}</h2><div><p>{t("Any browser on your network works. On Android 8 or newer, the app makes it easier.", "Qualquer navegador da sua rede serve. No Android 8 ou mais novo, o app facilita.")}</p><div class="row"><a class="btn" href="{PLAY}">{t("Android app", "App Android")}</a><a class="btn o" href="{href("phone")}">{t("How it works", "Como funciona")}</a></div></div></div>', "gold")


def help_page():
    q = [
        (t("New music is not showing", "A música nova não aparece"), t("Open Preferences, Sources, Local, and choose Update incrementally. Sonante does not look for new files on its own when it opens.", "Abra Preferências, Fontes, Local, e use Atualizar incrementalmente. O Sonante não procura arquivos novos sozinho ao abrir.")),
        (t("I deleted and recreated my music folder", "Apaguei e recriei a pasta de música"), t("Sonante tells you and waits. Choose Use the current folder or Remove the folder, on the computer or on the phone. No music file is deleted.", "O Sonante avisa e espera. Escolha Usar a pasta atual ou Remover a pasta, no computador ou no celular. Nenhum arquivo de música é apagado.")),
        (t("No sound in Direct", "Sem som em Direct"), t("Check that the DAC is on and not in use by another program. Shared is the quickest way to find out whether the problem is the output.", "Veja se o DAC está ligado e se outro programa não o está usando. Testar em Compartilhado é o jeito mais rápido de saber se o problema é a saída.")),
        (t("The phone does not connect", "O celular não conecta"), t("Both must be on the same network. Type the address and port exactly as shown in Preferences on the computer.", "Os dois precisam estar na mesma rede. Digite o endereço e a porta exatamente como aparecem nas Preferências do computador.")),
        (t("I have a new computer", "Troquei de computador"), t("Create a backup in Preferences and open it on the new one. If the music is in another library, only part of the items may be recognized.", "Crie um backup nas Preferências e abra no novo. Se a música estiver em outra biblioteca, só parte dos itens pode ser reconhecida.")),
        (t("I want to try another output", "Quero testar outra saída"), t("Preferences, Audio. Lower the volume on your equipment before choosing Direct.", "Preferências, Áudio. Baixe o volume do equipamento antes de escolher Direct.")),
    ]
    on, off, ask = t("On, can be turned off", "Ligado, pode desligar"), t("Off", "Desligado"), t("Only when you use it", "Só quando você usa")
    net = [
        [t("Missing covers", "Capas ausentes"), "MusicBrainz, Cover Art Archive", t("Album and artist names", "Nomes do álbum e do artista"), on],
        [t("Lyrics", "Letras"), "LRCLIB", t("Title, artist and album", "Título, artista e álbum"), on],
        [t("New version notice", "Aviso de versão nova"), "GitHub", t("A version request, at most once a day", "Consulta de versão, no máximo uma vez por dia"), on],
        [t("Headphone measurements", "Medições de fones"), "GitHub", t("Name of the requested file", "Nome do arquivo pedido"), t("Asks first", "Pergunta antes")],
        [t("Tag lookup", "Consulta de tags"), "MusicBrainz", t("Album and artist names", "Nomes do álbum e do artista"), ask],
        [t("Radio", "Rádio"), t("Radio Browser and the station", "Radio Browser e a emissora"), t("Your search; then the station’s stream", "A sua busca; depois, a transmissão da emissora"), ask],
        ["Plex", t("plex.tv and your server", "plex.tv e o seu servidor"), t("Sign-in and list of servers", "Autorização e lista de servidores"), off],
        ["Jellyfin, Navidrome", t("Your server", "O seu servidor"), t("Sign-in, searches and playback", "Acesso, buscas e reprodução"), off],
        ["Scrobbling", "Last.fm, ListenBrainz", t("Artist, track, album, duration and time", "Artista, faixa, álbum, duração e horário"), off],
    ]
    return top(t("Help, limits and privacy.", "Ajuda, limites e privacidade."),
               t("Short answers first. Bugs, suggestions and ideas are welcome on GitHub or by e-mail.", "Primeiro, as respostas curtas. Defeitos, sugestões e ideias são bem-vindos pelo GitHub ou por e-mail."),
               f'<div class="row"><a class="btn" href="{GH}/issues/new/choose">{t("Report a problem", "Relatar um problema")}</a><a class="btn o" href="mailto:{MAIL}">{MAIL}</a><a class="btn o" href="{GH}/blob/main/docs/GETTING_STARTED.md">{t("Getting started guide", "Guia de primeiros passos")}</a></div>') \
        + band('<dl class="dl">' + "".join(f"<div><dt>{a}</dt><dd>{b}</dd></div>" for a, b in q) + "</dl>") \
        + band(head(t("What uses the internet.", "O que usa a internet."), t("Any service you contact also sees your IP address. Sonante does not send this data to us.", "Todo serviço consultado também vê o seu endereço IP. O Sonante não envia esses dados para nós."))
               + table([t("Feature", "Recurso"), t("Talks to", "Fala com"), t("Sends", "Envia"), t("By default", "Padrão")], net)
               + f'<p class="mt"><a href="https://tiagoalam.github.io/Sonante/privacy.html">{t("Privacy policy for the Android app", "Política de privacidade do app Android")}</a></p>', "cream") \
        + band(head(t("Good to know before you install.", "Bom saber antes de instalar."), t("Sonante is in beta until version 1.0. These are today’s limits, in version 0.9.5.", "O Sonante está em beta até a versão 1.0. Estes são os limites de hoje, na versão 0.9.5."))
               + cards([
                   ("Jellyfin", t("Not included in the continuous A/B comparison, and neither is Navidrome.", "Fica fora da comparação A/B contínua, assim como o Navidrome.")),
                   (t("One player at a time", "Um player por vez"), t("There is no multi-room playback, and the phone does not play the music.", "Não toca em várias salas, e o celular não reproduz a música.")),
                   (t("Closing the window", "Fechar a janela"), t("Closes Sonante and stops the music. It does not stay in the tray.", "Fecha o Sonante e para a música. Ele não fica na bandeja.")),
                   (t("Tag editing", "Edição de tags"), t("Local FLAC only, with no undo after saving. CUE and SACD tracks cannot be edited.", "Só FLAC local, sem desfazer depois de gravar. Faixas de CUE e SACD não são editadas.")),
                   (t("Equalizer and Direct", "Equalizador e Direct"), t("Do not work together. The equalizer needs PipeWire.", "Não funcionam juntos. O equalizador precisa do PipeWire.")),
                   (t("Pause", "Pausa"), t("Pausing and resuming loses about 1 second in Direct and Shared, and about 0.14 second with the equalizer. Measured on a virtual output, not on a DAC.", "Pausar e continuar perde cerca de 1 segundo em Direct e Compartilhado, e cerca de 0,14 segundo com o equalizador. Medido em saída virtual, não em um DAC.")),
                   (t("Network folders", "Pastas de rede"), t("If only some folders answered when Sonante opened, the others enter when you open it again.", "Se só algumas pastas responderam quando o Sonante abriu, as outras entram quando você abrir de novo.")),
                   (t("Folders", "Pastas"), t("Browsing by folder is available on the phone, for local music. On the computer you browse by album, artist, year and genre.", "Navegar por pastas é possível no celular, para música local. No computador, a navegação é por álbum, artista, ano e gênero.")),
               ]), "blue")


BUILD = {"home": home, "features": features, "device": device, "sound": sound, "phone": phone_page, "install": install, "help": help_page}


def names():
    return {"home": "Sonante", "features": t("Features", "Recursos"), "device": t("Device", "Aparelho"), "sound": t("Sound", "Som"),
            "phone": t("Phone", "Celular"), "install": t("Install", "Instalar"), "help": t("Help", "Ajuda")}


def chrome(page):
    n = names()
    icon = ("" if PREVIEW or L == "en" else "../") + "img/icon.svg"
    links = "".join(f'<a href="{href(p)}"{" aria-current=page" if p == page else ""}>{n[p]}</a>' for p in PAGES[1:])
    other = "pt" if L == "en" else "en"
    f = "index.html" if page == "home" else page + ".html"
    lang = f"#{other}-{page}" if PREVIEW else (f"pt/{f}" if L == "en" else f"../{f}")
    h = f'<header><div class="in"><a class="brand" href="{href("home")}"><img src="{icon}" width="34" height="34" alt="">Sonante</a><nav aria-label="{t("Main", "Principal")}">{links}</nav><a class="lang" href="{lang}" lang="{t("pt-BR", "en")}">{t("Português", "English")}</a></div></header>'
    foot = f'<footer><div class="in"><span>© 2026 Tiago Alam · GPL-3.0</span><a href="{GH}">GitHub</a><a href="{GH}/releases">{t("Releases", "Versões")}</a><a href="{GH}/issues/new/choose">{t("Report a problem", "Relatar um problema")}</a><a href="mailto:{MAIL}">{t("Contact", "Contato")}</a><a href="https://github.com/sponsors/tiagoalam">{t("Sponsor", "Apoiar")}</a><a href="https://tiagoalam.github.io/Sonante/privacy.html">{t("App privacy", "Privacidade do app")}</a><p class="s" style="width:100%">{t("Screens from Sonante 0.9.1 with a demonstration library. Artists, albums and covers are fictional.", "Telas do Sonante 0.9.1, em inglês, com uma biblioteca de demonstração. Artistas, álbuns e capas são fictícios.")}</p></div></footer>'
    return h, foot


COPY = """document.addEventListener('click',async e=>{const b=e.target.closest('.copy');if(!b)return;const c=b.previousElementSibling,o=b.dataset.o||(b.dataset.o=b.textContent);
try{await navigator.clipboard.writeText(c.textContent);b.textContent=b.dataset.done;setTimeout(()=>b.textContent=o,1800)}catch{getSelection().selectAllChildren(c)}});"""
ROUTE = """const P=[...document.querySelectorAll('.page')],show=(y)=>{const h=location.hash.slice(1),t=h&&document.getElementById(h);
const p=t?t.closest('.page'):P.find(x=>x.id==='pt-home');P.forEach(x=>x.hidden=x!==p);document.documentElement.lang=p.id.startsWith('pt')?'pt-BR':'en';
if(t&&t!==p)t.scrollIntoView();else if(y!==0)scrollTo(0,0)};addEventListener('hashchange',show);show();"""


def main():
    global L, PREVIEW
    css = (ROOT / "style.css").read_text()
    if LOCAL:
        for d in ("dist", "preview"):
            shutil.rmtree(ROOT / d, ignore_errors=True)
            shutil.copytree(IMG, ROOT / d / "img")
            shutil.copytree(ROOT / "fonts", ROOT / d / "fonts")
        (ROOT / "preview/style.css").write_text(css)
    (OUT / "pt").mkdir(exist_ok=True)
    (OUT / "style.css").write_text(css)
    desc = lambda: t("Sonante is a free, open-source music player for Linux: local files, Plex, Jellyfin and Navidrome, direct output to your DAC and control from your phone.",
                     "Sonante é um player de música gratuito e de código aberto para Linux: arquivos locais, Plex, Jellyfin e Navidrome, saída direta para o DAC e controle pelo celular.")
    body = ""
    for L in ("en", "pt"):
        for p in PAGES:
            PREVIEW = False
            h, f = chrome(p)
            title = "Sonante · " + (t("Music player for Linux", "Player de música para Linux") if p == "home" else names()[p])
            up = "" if L == "en" else "../"
            fn = "index.html" if p == "home" else p + ".html"
            doc = f'''<!DOCTYPE html>
<html lang="{t("en", "pt-BR")}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<meta name="description" content="{desc()}"><meta property="og:title" content="{title}"><meta property="og:description" content="{desc()}"><meta property="og:image" content="https://tiagoalam.github.io/Sonante/img/og.jpg"><meta property="og:type" content="website"><meta name="twitter:card" content="summary_large_image">
<link rel="alternate" hreflang="en" href="https://tiagoalam.github.io/Sonante/{fn}"><link rel="alternate" hreflang="pt-BR" href="https://tiagoalam.github.io/Sonante/pt/{fn}">
<link rel="icon" href="{up}img/icon.svg"><link rel="stylesheet" href="{up}style.css?v=2"></head><body>
{h}<main>{BUILD[p]()}</main>{f}<script>{{{COPY}}}</script></body></html>'''
            (OUT / ("pt" if L == "pt" else "") / fn).write_text(doc)
            PREVIEW = True
            h, f = chrome(p)
            body += f'<div class="page" id="{L}-{p}" hidden>{h}<main>{BUILD[p]()}</main>{f}</div>\n'
    if not LOCAL:
        return
    (ROOT / "preview/index.html").write_text(f'''<!DOCTYPE html>
<html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Prévia do site do Sonante</title>
<link rel="icon" href="img/icon.svg"><link rel="stylesheet" href="style.css"></head><body>
<div class="note">Prévia privada, nada publicado. As telas são capturas reais da 0.9.1, em inglês, feitas na auditoria.</div>
{body}<script>{{{ROUTE}{COPY}}}</script></body></html>''')


main()
