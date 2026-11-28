# Verificação de atualizações

O Sonante consulta `https://api.github.com/repos/tiagoalam/Sonante/releases/latest` por HTTPS, sem token e sem credenciais do usuário. A requisição envia os cabeçalhos públicos recomendados pela API GitHub, tem limite de cinco segundos e não segue redirecionamentos. A resposta só é usada quando tag, URL do release, `draft` e `prerelease` passam pela validação. O link apresentado é reconstruído no endereço oficial do repositório a partir de uma tag SemVer validada.

A verificação automática é habilitada por padrão e consulta no máximo uma vez a cada 24 horas. Erros comuns permitem nova tentativa após uma hora; respostas 403/429 aguardam seis horas. ETag permite uma resposta 304. A preferência, horários de tentativa/sucesso, última versão conhecida e versão dispensada ficam em `update-check.json` no perfil ativo, sem tokens ou dados musicais. A verificação manual ignora os intervalos e a preferência automática.

Builds de desenvolvimento não fazem consultas automáticas. A versão instalada vem de `AppHandle::package_info()` do Tauri; a versão da tela Sobre usa a mesma fonte. `package.json`, Cargo e `tauri.conf.json` continuam mantendo seus metadados de release alinhados, mas não são consultados em paralelo em tempo de execução.

O verificador descobre e compara versões, mas não afirma que existe instalador compatível. Não baixa nem executa pacotes. O resultado abre somente a página oficial da release; compatibilidade de arquitetura, método de instalação (incluindo ARM, pacman, APT e DNF) e atualização gerenciada permanecem etapas futuras.

A requisição não inclui biblioteca, álbuns, histórico, equipamentos, caminhos pessoais ou credenciais Plex/Subsonic. Nenhuma telemetria adicional é enviada.
