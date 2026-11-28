# EQ-PRESETS-02 — catálogo de presets embutidos

## Referência e escopo

A tabela `PresetProvider::EQ::EQ_LOOKUP_TABLE()` do [JDSP4Linux](https://github.com/Audio4Linux/JDSP4Linux/blob/3b92457078f4b3943393b392d9f321dfda2424f8/src/data/PresetProvider.cpp) foi conferida no commit `3b92457078f4b3943393b392d9f321dfda2424f8` (master consultada em 2026-11-26). Ela contém os 18 nomes abaixo e usa 15 bandas gráficas. O cabeçalho do arquivo declara GPL-3.0-or-later.

O Sonante usa filtros paramétricos. Nenhum vetor de 15 bandas, implementação DSP ou código do JDSP4Linux foi copiado; não foi adicionada dependência. As curvas foram desenhadas independentemente, tomando os nomes e as intenções gerais como referência. Os nomes da tabela são atribuídos ao catálogo de referência; o código do Sonante permanece sob a licença já declarada pelo projeto.

## Correspondência

O inventário foi lido no HEAD inicial `d52a018`. Havia Flat, Pop, Rock, Jazz, Classic, Hip-Hop, Acoustic, R&B e Electronic com correspondência nominal; “Vocal Booster” não existia por nome, mas “Voices” já ocupava a mesma intenção e foi reaproveitado. As curvas desses estilos equivalentes foram substituídas nos IDs atuais. Os oito estilos restantes foram adicionados.

| JamesDSP | Existia no Sonante? | Nome e ID inicial | Preset Sonante final | ID persistente | Ação |
|---|---|---|---|---|---|
| Flat | Sim | Flat (`flat`) | Flat | `flat` | Manter neutro |
| Pop | Sim | Pop (`style_pop_v2`) | Pop | `style_pop_v2` | Substituir curva |
| Rock | Sim | Rock (`style_rock_v2`) | Rock | `style_rock_v2` | Substituir curva |
| Jazz | Sim | Jazz (`style_jazz_v2`) | Jazz | `style_jazz_v2` | Substituir curva |
| Classic | Sim | Classic (`tone_classic_v3`) | Classic | `tone_classic_v3` | Substituir curva |
| Bass | Não | — | Bass | `style_bass_v1` | Adicionar |
| Clear | Não | — | Clear | `style_clear_v1` | Adicionar |
| Hip-Hop | Sim | Hip-Hop (`tone_hip_hop_v3`) | Hip-Hop | `tone_hip_hop_v3` | Substituir curva |
| Dubstep | Não | — | Dubstep | `style_dubstep_v1` | Adicionar |
| Movie | Não | — | Movie | `style_movie_v1` | Adicionar |
| Metal | Não | — | Metal | `style_metal_v1` | Adicionar |
| Vocal Booster | Sim, por equivalência | Voices (`voices_v2`) | Vocal Booster | `voices_v2` | Atualizar e renomear, sem segundo preset vocal |
| Hardstyle | Não | — | Hardstyle | `style_hardstyle_v1` | Adicionar |
| Acoustic | Sim | Acoustic (`style_acoustic_v2`) | Acoustic | `style_acoustic_v2` | Substituir curva |
| R&B | Sim | R&B (`tone_rnb_v3`) | R&B | `tone_rnb_v3` | Substituir curva |
| Electronic | Sim | Electronic (`style_electronic_v2`) | Electronic | `style_electronic_v2` | Substituir curva |
| Deep Bass | Não | — | Deep Bass | `style_deep_bass_v1` | Adicionar perfil subgrave distinto de Bass |
| Beats | Não | — | Beats | `style_beats_v1` | Adicionar com redução de graves e médios baixos |

Vocal Booster reaproveita `voices_v2`: ambos elevam presença vocal e reduzem mascaramento nos médios baixos; uma segunda opção de mesma intenção criaria uma duplicata. Beats reduz graves, coerente com o perfil de referência. Bass enfatiza impacto e corpo; Deep Bass concentra a elevação mais abaixo e corta mais os médios baixos. Clear reduz o excesso baixo e destaca presença e extensão, sem elevar toda a faixa.

## Catálogo final e compatibilidade

O catálogo normal contém 27 presets em quatro grupos. Cada identidade embutida aparece uma vez e os nomes desses presets são únicos nas traduções suportadas.

| Grupo | Nome e ID |
|---|---|
| Reference | Flat (`flat`) |
| Styles | Rock (`style_rock_v2`), Reggae (`style_reggae_v2`), Jazz (`style_jazz_v2`), Electronic (`style_electronic_v2`), Pop (`style_pop_v2`), Acoustic (`style_acoustic_v2`), Bass (`style_bass_v1`), Deep Bass (`style_deep_bass_v1`), Clear (`style_clear_v1`), Dubstep (`style_dubstep_v1`), Movie (`style_movie_v1`), Metal (`style_metal_v1`), Hardstyle (`style_hardstyle_v1`), Beats (`style_beats_v1`), Classic (`tone_classic_v3`), Dance (`tone_dance_v3`), Hip-Hop (`tone_hip_hop_v3`), R&B (`tone_rnb_v3`), Vocal Booster (`voices_v2`) |
| Moods | Balanced (`mood_balanced_v2`), Relaxing (`mood_relaxing_v2`), Energetic (`mood_energetic_v2`), Cozy (`mood_cozy_v2`) |
| Tonal options | Gentle bass (`gentle_bass_v2`), Smooth (`smooth_v2`), Light loudness (`light_loudness_v2`) |

Reggae e Dance não têm correspondência direta na tabela de referência e foram mantidos. Também foram mantidos os quatro moods e as três opções tonais exclusivas do Sonante. Não há grupo paralelo JamesDSP.

Os IDs canônicos existentes foram preservados, inclusive `style_*_v2`, `tone_*_v3` e `voices_v2`; os IDs pessoais, cópias de presets, estado EQ ligado/desligado e associações de equipamento não são regravados por um refresh do catálogo. As novas identidades usam `style_*_v1`. Referências antigas continuam resolvíveis com seus coeficientes guardados. Quando uma referência antiga que duplicaria um nome atual está ativa ou associada a equipamento, a interface mostra “Saved compatibility preset (ID)” / “Preset de compatibilidade salvo (ID)” dentro do grupo legado. Isso preserva a referência sem mostrar outro Rock, Pop ou Jazz com o mesmo nome. Presets pessoais homônimos permanecem no grupo pessoal e não são alterados.

## Respostas e headroom

O teste calcula cada cascata em 2.049 pontos logarítmicos entre 20 Hz e 20 kHz, valida resposta finita e polos estáveis em 44,1, 48, 96 e 192 kHz, e calcula as dez frequências de referência (31, 63, 125, 250, 500, 1k, 2k, 4k, 8k e 16k Hz). O Flat é a resposta tonal zero. O arquivo [EQ-PRESETS-02-response.tsv](EQ-PRESETS-02-response.tsv) contém, por frequência, a resposta antiga no HEAD inicial e a nova resposta em 48 kHz. Para oito estilos adicionados, as colunas antigas são `N/A`.

`old_tonal_db` e `new_tonal_db` mostram a curva sem preamp, portanto isolam a distribuição espectral em relação ao Flat. `old_total_db` e `new_total_db` somam o preamp efetivo calculado; a tabela também separa o preamp solicitado, o limite da cascata, o limite do resampler e o teto de saída. Isso evidencia por que esses perfis devem ser comparados em volume semelhante: o algoritmo existente pode reduzir o nível geral bastante para curvas com vários reforços.

Não foi alterada a proteção. Em 48 kHz ela mantém o teto de -1 dB e calcula `effective_preamp_db = min(requested_preamp_db, 0) + ceiling_db - filter_bound_db - resampler_bound_db`. Os presets revisados usam preamp solicitado zero; nos antigos `tone_*_v3`, o preamp também subtraía uma estimativa manual dos reforços e depois recebia a atenuação de segurança completa, causando uma redução em duplicidade. A nova definição remove esse preamp de dados duplicado e deixa a proteção existente calcular a redução uma única vez. Nenhum limite foi contornado e não há normalização automática.

O Rock ilustra a diferença tonal medida a 48 kHz: sem preamp, a curva vai de +3,56 dB em 31 Hz a +4,69 dB em 4 kHz, com -0,96 dB em 250 Hz; a segurança calcula preamp efetivo de -9,17 dB. O padrão de filtros continua distinto mesmo com a atenuação global. Bass e Deep Bass têm respostas diferentes nos subgraves e na região de 125–250 Hz. As afirmações são medições da resposta calculada, não resultados de escuta humana.

Os testes de PEQ converteram os 27 presets em cada uma das quatro taxas: um único estágio de preamp, seguido por exatamente um filtro para cada banda habilitada, sem aplicação dupla. Um teste de transporte falso aplicou Rock, conferiu o snapshot de filtros e pipeline e confirmou o ID `style_rock_v2` publicado. Nenhum algoritmo operacional de DSP ou lifecycle de MPD foi modificado.

## Validação executada

- `CARGO_BUILD_JOBS=2 cargo test --manifest-path src-tauri/Cargo.toml --locked --offline equalizer::`: 23 passaram.
- Testes direcionados `every_builtin_converts_to_one_preamp_and_each_enabled_filter_once` e `selected_canonical_style_is_rendered_once_and_published_with_the_same_id`: 2 passaram.
- `cargo check --manifest-path src-tauri/Cargo.toml --locked --offline`: passou.
- `NODE_OPTIONS=--max-old-space-size=512 node --test --test-concurrency=1 src/utils/*.test.mjs tests/*.test.mjs`: 204 passaram.
- `npm run build`: passou; Vite emitiu apenas o aviso já conhecido de chunk principal acima de 500 kB.
- `git diff --check`: passou.

A suíte Rust completa também foi executada serialmente, mas não é considerada verde: 1.886 passaram, 68 falharam e 15 foram ignorados. A qualificação 0.7.2 informa que essa suíte depende de três raízes privadas de fixtures explicitamente fornecidas, que não estavam definidas neste ambiente; por isso o resultado completo permanece inconclusivo e as falhas não foram atribuídas ao EQ. O conjunto direcionado de EQ/DSP passou. Um teste de socket local que falhou com `EPERM` no sandbox passou quando repetido com permissão de socket; isso não remove as 68 falhas do ensaio completo.
