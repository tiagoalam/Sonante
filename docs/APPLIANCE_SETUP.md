# Dedicated Sonante device (Debian or Ubuntu, ARM64)

For a board that only plays music: it signs in by itself and opens Sonante in the
Appliance interface. Sonante must be installed from its package.

```bash
bash scripts/setup-appliance.sh --dry-run --user "$USER"   # shows what would be done
sudo bash scripts/setup-appliance.sh                       # asks before changing anything
sudo bash scripts/setup-appliance.sh --undo                # puts everything back
```

What it does:

1. Turns on automatic login for one user, in GDM, LightDM or SDDM.
2. Turns on **Open Sonante when the system starts**, the same option as in Preferences → Interface.
3. Chooses the Appliance interface. Before the first run of Sonante, choose it in the welcome wizard.

**Automatic login means no password:** whoever turns the device on sees the files of
that account. The system keyring may still ask for the password.

If the system, the architecture or the login manager is not recognized, or if another
user already signs in automatically, the script stops and changes nothing. A copy of each
changed file stays in `/var/lib/sonante-setup-appliance`. `--undo` does not touch a file
that was changed later; it says where the original copy is.

To turn off or restart the device from the phone, turn on the option in Preferences →
Network & Services → Sonante Remote. The phone shows the buttons only if the system
allows them without a password.

On any other Linux computer, only the option in Preferences is needed.

## If Sonante closes by itself

In the Appliance interface Sonante opens again after a crash: after 3, 10 and 30 seconds,
three times at most. After 10 minutes open the count starts over. The queue comes back
stopped; nothing plays by itself. Closed by you, by the system or by `kill`, it stays closed,
and so does an opening that was refused with a message.

This is part of Sonante. The script and the start file do not change, and it also works when
Sonante is opened by the icon. To turn it off, choose the Desktop interface in Preferences →
Interface. It is decided when Sonante opens, so a change of interface counts from the next
opening on; going back to Desktop counts at once.

---

# Aparelho dedicado (Debian ou Ubuntu, ARM64)

Para uma placa que só toca música: ela entra sozinha e abre o Sonante na interface
Appliance. O Sonante precisa estar instalado pelo pacote. Os comandos são os três acima:
o primeiro só mostra, o segundo pergunta antes de mudar, o terceiro desfaz.

**Com o login automático não há senha:** quem ligar o aparelho vê os arquivos dessa conta.

Se o sistema, a arquitetura ou o gerenciador de login não for reconhecido, ou se outro
usuário já entrar sozinho, o script para sem mudar nada. As cópias ficam em
`/var/lib/sonante-setup-appliance`.

## Se o Sonante fechar sozinho

Na interface Appliance o Sonante reabre depois de uma queda: após 3, 10 e 30 segundos, no
máximo três vezes. Depois de 10 minutos aberto a contagem recomeça. A fila volta parada; nada
toca sozinho. Fechado por você, pelo sistema ou por `kill`, continua fechado. Uma abertura
recusada com mensagem também.

Isso faz parte do Sonante. O script e o arquivo de início não mudam, e vale também quando ele
é aberto pelo ícone. Para desligar, escolha a interface Desktop em Preferências → Interface.
A decisão é tomada quando o Sonante abre: passar para Appliance vale da próxima abertura em
diante; voltar para Desktop vale na hora.
