//! Every string the window shows, in Brazilian Portuguese and English.
//! `{}` marks a value filled in with `fill`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Pt,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Pt => "pt",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        if c.starts_with("pt") {
            Some(Lang::Pt)
        } else if c.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }

    pub fn tr(self, s: S) -> &'static str {
        match self {
            Lang::Pt => s.pt(),
            Lang::En => s.en(),
        }
    }

    /// The template of `s` with each `{}` replaced by the next argument.
    pub fn fill(self, s: S, args: &[&str]) -> String {
        fill(self.tr(s), args)
    }

    /// A number with one decimal: "0,7" in Portuguese, "0.7" in English.
    pub fn tenths(self, tenths: i32) -> String {
        let sign = if tenths < 0 { "-" } else { "" };
        let t = tenths.abs();
        let sep = match self {
            Lang::Pt => ',',
            Lang::En => '.',
        };
        format!("{sign}{}{sep}{}", t / 10, t % 10)
    }

    /// A whole number with thousands grouped: "4.080" in Portuguese, "4,080" in English.
    pub fn int(self, n: u64) -> String {
        let sep = match self {
            Lang::Pt => '.',
            Lang::En => ',',
        };
        let digits = n.to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3);
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(sep);
            }
            out.push(c);
        }
        out
    }
}

pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    let mut i = 0;
    while let Some(p) = rest.find("{}") {
        out.push_str(&rest[..p]);
        out.push_str(args.get(i).copied().unwrap_or(""));
        i += 1;
        rest = &rest[p + 2..];
    }
    out.push_str(rest);
    out
}

macro_rules! strings {
    ($($key:ident => $pt:literal, $en:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum S { $($key),* }

        #[cfg(test)]
        pub const ALL: &[S] = &[$(S::$key),*];

        impl S {
            pub fn pt(self) -> &'static str {
                match self { $(S::$key => $pt),* }
            }
            pub fn en(self) -> &'static str {
                match self { $(S::$key => $en),* }
            }
        }
    };
}

strings! {
    WindowTitle => "rvt · Rapoo VT", "rvt · Rapoo VT";

    // Navigation
    NavDpi => "DPI", "DPI";
    NavPerformance => "Desempenho", "Performance";
    NavSensor => "Sensor", "Sensor";
    NavButtons => "Botões", "Buttons";
    NavPower => "Energia", "Power";
    NavBackup => "Backup", "Backup";
    NavPreferences => "Preferências", "Preferences";
    NavAbout => "Sobre", "About";

    // Device header (top of the sidebar)
    DeviceGeneric => "Rapoo VT {}", "Rapoo VT {}";
    LinkReceiver => "Receptor 2,4 GHz", "2.4 GHz receiver";
    LinkCable => "Cabo USB", "USB cable";
    FirmwareTip => "Firmware do mouse: {}", "Mouse firmware: {}";
    RefreshTip => "Atualizar (F5)", "Refresh (F5)";
    DemoBadge => "Demonstração", "Demo";
    DemoNote => "Nenhum mouse real é alterado.", "No real mouse is changed.";
    TopNoDevice => "Nenhum mouse", "No mouse";
    TopSearching => "Procurando…", "Searching…";
    TopAsleep => "Mouse em repouso", "Mouse asleep";
    TopSeveral => "Vários mouses", "Several mice";
    TopFailed => "Sem comunicação", "No connection";
    BatteryChip => "{}%", "{}%";
    BatteryA11y => "Bateria: {}%", "Battery: {}%";
    BatteryLowA11y => "Bateria fraca: {}%", "Battery low: {}%";
    DpiChip => "{} DPI", "{} DPI";
    DpiA11y => "DPI atual: {}", "Current DPI: {}";

    // Notices
    BannerVendor => "O app A HUB está aberto. Feche-o para que as respostas do mouse não se misturem.",
        "The A HUB app is open. Close it so the mouse's replies don't get mixed up.";

    // Connection states
    SearchingTitle => "Procurando o mouse…", "Looking for the mouse…";
    SearchingBody => "Isso leva só um instante.", "This takes only a moment.";
    NotFoundTitle => "Nenhum dispositivo Rapoo encontrado", "No Rapoo device found";
    NotFoundBody => "Conecte o receptor 2,4 GHz ou o cabo USB. O rvt procura de novo a cada 3 segundos.",
        "Plug in the 2.4 GHz receiver or the USB cable. rvt looks again every 3 seconds.";
    SearchAgain => "Procurar de novo", "Search again";
    SeveralTitle => "Há mais de um dispositivo Rapoo conectado", "More than one Rapoo device is connected";
    SeveralBody => "Desconecte o receptor ou o cabo que você não quer configurar e procure de novo.",
        "Unplug the receiver or cable you don't want to configure, then search again.";
    AsleepTitle => "O mouse não está respondendo", "The mouse isn't answering";
    AsleepBody => "Ele deve estar em repouso ou desligado. Mexa o mouse: o rvt tenta de novo assim que ele acordar.",
        "It's probably asleep or switched off. Move the mouse: rvt tries again as soon as it wakes up.";
    TryAgain => "Tentar de novo", "Try again";
    FailedTitle => "Não foi possível falar com o mouse", "Couldn't talk to the mouse";
    FailedBody => "Desconecte e conecte de novo o receptor ou o cabo e tente outra vez.",
        "Unplug the receiver or cable, plug it back in and try again.";
    TechDetails => "Detalhes técnicos (em inglês)", "Technical details";
    WorkerStopped => "A conexão com o mouse parou. Tente de novo; se não voltar, feche e abra o rvt.",
        "The connection to the mouse stopped. Try again; if it doesn't come back, close and reopen rvt.";
    PendingKeptOne => "Sua alteração fica guardada até o mouse responder.",
        "Your change is kept until the mouse answers.";
    PendingKeptMany => "Suas {} alterações ficam guardadas até o mouse responder.",
        "Your {} changes are kept until the mouse answers.";

    // Floating bar
    Synced => "Sincronizado com o mouse", "In sync with the mouse";
    Refresh => "Atualizar", "Refresh";
    PendingOne => "1 alteração pendente", "1 unsaved change";
    PendingMany => "{} alterações pendentes", "{} unsaved changes";
    Discard => "Descartar", "Discard";
    Apply => "Aplicar", "Apply";
    ApplyTip => "Aplicar (Ctrl+S)", "Apply (Ctrl+S)";
    ApplyOne => "Aplicar 1 alteração", "Apply 1 change";
    ApplyMany => "Aplicar {} alterações", "Apply {} changes";
    ApplyingStart => "Lendo o mouse antes de salvar…", "Reading the mouse before saving…";
    ApplyingBackup => "Backup salvo. Salvando…", "Backup saved. Saving…";
    Applying => "Salvando no mouse: {} de {}", "Saving to the mouse: {} of {}";
    WaitingCommit => "Aguardando o mouse salvar…", "Waiting for the mouse to save…";
    Saved => "Salvo no mouse", "Saved to the mouse";
    NothingChanged => "O mouse já tinha esses valores", "The mouse already had these values";
    NotConfirmed => "Enviado, mas o mouse não confirmou que salvou. Clique em Atualizar para conferir.",
        "Sent, but the mouse didn't confirm the save. Click Refresh to check.";
    Unconfirmable => "Enviado sem confirmação de que o mouse salvou. Espere uns segundos e clique em Atualizar.",
        "Sent, but the save couldn't be confirmed. Wait a few seconds, then click Refresh.";
    Mismatch => "O mouse não guardou “{}” nem o que vinha depois. Feche o A HUB, se estiver aberto, e aplique de novo.",
        "The mouse didn't keep “{}” or anything after it. Close the A HUB app if it's open, then apply again.";
    MismatchUnknown => "O mouse não guardou um dos valores nem o que vinha depois. Feche o A HUB, se estiver aberto, e aplique de novo.",
        "The mouse didn't keep one of the values or anything after it. Close the A HUB app if it's open, then apply again.";
    WriteAsleep => "O mouse não está respondendo. Mexa o mouse e aplique de novo.",
        "The mouse isn't answering. Move it and apply again.";
    WriteRejected => "O mouse recusou as alterações. Clique em Atualizar e aplique de novo.",
        "The mouse refused the changes. Click Refresh, then apply again.";
    WriteInvalid => "Estas alterações não podem ser salvas juntas. Revise os valores e aplique de novo.",
        "These changes can't be saved together. Check the values and apply again.";
    WriteIo => "A comunicação com o mouse falhou ao salvar. Clique em Atualizar e aplique de novo.",
        "Talking to the mouse failed while saving. Click Refresh, then apply again.";
    WriteProfileChanged => "O mouse mudou de perfil antes de salvar. Nada foi salvo. Confira o perfil mostrado agora e edite de novo.",
        "The mouse changed profile before saving. Nothing was saved. Check the profile shown now and edit again.";
    ClosingAfterWrite => "A janela fecha assim que o mouse terminar de salvar.", "The window closes as soon as the mouse has saved.";
    NoMouseBar => "Conecte o mouse para editar as configurações.", "Connect the mouse to edit its settings.";
    NoMouseBarAsleep => "Mexa o mouse para continuar.", "Move the mouse to continue.";
    PendingNote => "alteração pendente", "unsaved change";
    MacroUnsavedBar => "Macro {} com alterações não salvas", "Macro {} has unsaved changes";
    SaveMacroTip => "Salvar no mouse (Ctrl+S)", "Save to mouse (Ctrl+S)";

    // Closing with unsaved work
    CloseTitle => "Fechar sem aplicar?", "Close without applying?";
    ClosePendingOne => "1 alteração ainda não foi aplicada ao mouse.", "1 change hasn't been applied to the mouse yet.";
    ClosePendingMany => "{} alterações ainda não foram aplicadas ao mouse.", "{} changes haven't been applied to the mouse yet.";
    CloseLost => "Ao fechar, o que não foi aplicado se perde.", "Closing now loses what wasn't applied.";
    CloseAnyway => "Fechar sem aplicar", "Close without applying";

    // Generic
    On => "Ligado", "On";
    Off => "Desligado", "Off";
    Cancel => "Cancelar", "Cancel";
    Close => "Fechar", "Close";

    // DPI page
    DpiTitle => "DPI", "DPI";
    DpiDesc => "A sensibilidade do mouse em cada estágio do botão de DPI.",
        "The mouse's sensitivity at each stage of the DPI button.";
    DpiUnit => "DPI", "DPI";
    ActiveDpiA11y => "DPI do estágio ativo: {}", "Active stage DPI: {}";
    StageOf => "Estágio {} de {}", "Stage {} of {}";
    StagesCard => "Estágios", "Stages";
    StagesHelp => "De 50 a 30000 DPI, em passos de 50. O mouse aceita até 7 estágios.",
        "50 to 30000 DPI, in steps of 50. The mouse holds up to 7 stages.";
    Stage => "Estágio {}", "Stage {}";
    MakeActiveA11y => "Usar o estágio {} como ativo", "Make stage {} active";
    RemoveA11y => "Remover o estágio {}", "Remove stage {}";
    AddStage => "Adicionar estágio", "Add stage";
    AxesCard => "Eixos", "Axes";
    SeparateXY => "DPI separado para X e Y", "Separate X and Y DPI";
    SeparateXYHelp => "Use valores diferentes na horizontal e na vertical.",
        "Use different values for horizontal and vertical movement.";
    DpiA11yStage => "DPI do estágio {}", "Stage {} DPI";
    DpiXA11y => "DPI X do estágio {}", "Stage {} X DPI";
    DpiYA11y => "DPI Y do estágio {}", "Stage {} Y DPI";

    // Performance page
    PerfTitle => "Desempenho", "Performance";
    PerfDesc => "Com que frequência o mouse responde e como o sensor trabalha.",
        "How often the mouse reports, and how the sensor works.";
    RatesCard => "Taxas", "Rates";
    Polling => "Taxa de polling", "Polling rate";
    PollingHelp => "Taxas mais altas reduzem a latência e gastam mais bateria.",
        "Higher rates cut latency and use more battery.";
    PollingUnknownValue => "Desconhecida", "Unknown";
    KeyScan => "Taxa de varredura dos botões", "Button scan rate";
    KeyScanHelp => "Leituras dos botões por segundo, em Hz.", "Button reads per second, in Hz.";
    SensorModeCard => "Modo do sensor", "Sensor mode";
    SensorModeHelp => "Cada taxa de polling guarda o próprio modo; este é o de {} Hz.",
        "Each polling rate keeps its own mode; this one is for {} Hz.";
    SensorModeUnknownRate => "A taxa de polling guardada no mouse é desconhecida; escolha uma taxa acima para ver os modos.",
        "The polling rate stored on the mouse is unknown; pick a rate above to see the modes.";
    ModeAvailable => "{} a {} Hz", "{} to {} Hz";
    ModeAvailableSpoken => "Disponível de {} a {} Hz", "Available from {} to {} Hz";
    ModeOffice => "Office", "Office";
    ModeBalanced => "Balanced", "Balanced";
    ModeFirepower => "Firepower", "Firepower";
    ModeHypercore => "Hyper Core", "Hyper Core";
    ModeCompetitive => "Competitive", "Competitive";
    ModeFrenzy => "Frenzy", "Frenzy";
    ModeUnknown => "Modo desconhecido ({})", "Unknown mode ({})";

    // Sensor page
    SensorTitle => "Sensor", "Sensor";
    SensorDesc => "Como o sensor lê a superfície.", "How the sensor reads the surface.";
    TrackingCard => "Rastreamento", "Tracking";
    Lod => "Distância de levantamento", "Lift-off distance";
    LodValue => "{} mm", "{} mm";
    SensorAngle => "Ângulo do sensor", "Sensor angle";
    AngleValue => "{}°", "{}°";
    TrackingHelp => "A distância é a altura em que o sensor para de ler; o ângulo compensa a pegada.",
        "Lift-off is the height where tracking stops; the angle compensates for your grip.";
    CorrectionsCard => "Correções", "Corrections";
    CorrectionsHelp => "A sincronia de movimento acrescenta um pouco de latência.", "Motion sync adds a little latency.";
    MotionSync => "Sincronia de movimento", "Motion sync";
    MotionSyncHelp => "Alinha as leituras com a taxa de polling.", "Aligns sensor reads with the polling rate.";
    AngleSnap => "Correção de ângulo", "Angle snapping";
    AngleSnapHelp => "Endireita movimentos quase retos.", "Straightens nearly straight movements.";
    Ripple => "Controle de ondulação", "Ripple control";
    RippleHelp => "Suaviza o tremor em DPI alto.", "Smooths jitter at high DPI.";
    Glass => "Modo vidro", "Glass mode";
    GlassHelp => "Para usar o mouse sobre vidro.", "For using the mouse on glass.";

    // Buttons page
    ButtonsTitle => "Botões", "Buttons";
    ButtonsDesc => "O que cada botão faz e quão rápido o clique responde.",
        "What each button does and how fast a click responds.";
    DebounceCard => "Atraso do clique", "Click delay";
    DebouncePress => "Ao pressionar", "On press";
    DebounceRelease => "Ao soltar", "On release";
    DebounceHelp => "Tempo que o mouse espera antes de aceitar o clique. Valores menores respondem mais rápido; valores maiores evitam cliques duplos. Acima de 16\u{a0}ms, só valores pares.",
        "How long the mouse waits before accepting a click. Lower values respond faster; higher values prevent double clicks. Above 16\u{a0}ms, even values only.";
    MsValue => "{} ms", "{} ms";
    SlotsCard => "Funções dos botões", "Button functions";
    SlotLeft => "Esquerdo", "Left";
    SlotMiddle => "Meio (roda)", "Middle (wheel)";
    SlotRight => "Direito", "Right";
    SlotDpiUp => "DPI +", "DPI up";
    SlotDpiDown => "DPI −", "DPI down";
    SlotForward => "Avançar", "Forward";
    SlotBack => "Voltar", "Back";
    SlotWheelUp => "Roda para cima", "Wheel up";
    SlotWheelDown => "Roda para baixo", "Wheel down";
    SlotBottom => "Botão de baixo", "Bottom button";
    SlotNone => "Sem botão conhecido", "No known button";
    FnLeft => "Clique esquerdo", "Left click";
    FnRight => "Clique direito", "Right click";
    FnMiddle => "Clique do meio", "Middle click";
    FnBack => "Voltar", "Back";
    FnForward => "Avançar", "Forward";
    FnMouseMask => "Botão do mouse (máscara {})", "Mouse button (mask {})";
    FnDpiUp => "Próximo estágio de DPI", "Next DPI stage";
    FnDpiDown => "Estágio de DPI anterior", "Previous DPI stage";
    FnDpiOther => "Função de DPI {}", "DPI function {}";
    FnPolling => "Troca da taxa de polling", "Change polling rate";
    FnUnassigned => "Sem função (padrão do firmware)", "Unassigned (firmware default)";
    FnUnknown => "Função não reconhecida", "Unrecognised function";

    // Power page
    PowerTitle => "Energia", "Power";
    PowerDesc => "Bateria, repouso e potência do rádio.", "Battery, sleep and radio power.";
    BatteryCard => "Bateria", "Battery";
    Sleep => "Repouso após", "Sleep after";
    SleepHelp => "Tempo sem uso até o mouse entrar em repouso.", "Idle time before the mouse goes to sleep.";
    MinValue => "{} min", "{} min";
    LowBattery => "Aviso de bateria fraca", "Low-battery light";
    LowBatteryHelp => "Acende a luz do mouse quando a bateria está acabando.",
        "Lights the mouse's LED when the battery runs low.";
    RadioCard => "Rádio", "Radio";
    RfPower => "Potência do rádio", "Radio power";
    RfPowerHelp => "Adaptativo economiza bateria; máximo mantém o sinal mais forte.",
        "Adaptive saves battery; maximum keeps the signal strongest.";
    RfUnknown => "O mouse guarda um valor desconhecido ({}).", "The mouse holds an unknown value ({}).";
    Adaptive => "Adaptativo", "Adaptive";
    Maximum => "Máximo", "Maximum";

    // Backup page
    BackupTitle => "Backup", "Backup";
    BackupDesc => "Cópias das configurações do mouse para voltar atrás quando quiser.",
        "Copies of the mouse's settings, so you can go back whenever you want.";
    SaveNowCard => "Backup manual", "Manual backup";
    SaveNowLabel => "Salvar as configurações atuais", "Save the current settings";
    SaveNow => "Salvar backup", "Save backup";
    BackupSaving => "Salvando backup…", "Saving the backup…";
    BackupAuto => "Um backup é salvo automaticamente antes de alterar as configurações ou os botões de um perfil.",
        "A backup is saved automatically before a profile's settings or buttons are changed.";
    BackupFolder => "Os backups ficam em:", "Backups are kept in:";
    BackupMemory => "No modo de demonstração, os backups ficam só na memória.",
        "In demo mode, backups stay in memory only.";
    BackupSaved => "Backup salvo às {}", "Backup saved at {}";
    // "à 01:05": one o'clock takes the singular.
    BackupSavedAtOne => "Backup salvo à {}", "Backup saved at {}";
    BackupSaveFailed => "Não foi possível salvar o backup.", "Couldn't save the backup.";
    BackupSaveFailedHint => "Confira se há espaço livre e permissão na pasta e tente de novo.",
        "Check the folder's free space and permissions, then try again.";
    SavedCard => "Backups salvos", "Saved backups";
    BackupEmpty => "Nenhum backup ainda", "No backups yet";
    BackupEmptyHint => "Eles aparecem aqui quando você salva um backup ou aplica uma alteração.",
        "They appear here when you save a backup or apply a change.";
    BackupLoading => "Lendo a pasta de backups…", "Reading the backup folder…";
    BackupEntry => "Perfil {} · firmware {}", "Profile {} · firmware {}";
    ProfileN => "Perfil {}", "Profile {}";
    Restore => "Restaurar…", "Restore…";
    RestoreA11y => "Restaurar o backup de {}", "Restore the backup from {}";
    // A backup as the screen reader names it: its date (with the seconds when two share
    // the minute) and its profile.
    BackupSpoken => "{}, perfil {}", "{}, profile {}";
    RestoreBlocked => "Aplique ou descarte as alterações pendentes antes de restaurar.",
        "Apply or discard your unsaved changes before restoring.";
    RestorePlanTitle => "Restaurar o backup de {}", "Restore the backup from {}";
    RestorePlanTitleShort => "Restaurar este backup", "Restore this backup";
    RestorePlanDesc => "Só as configurações abaixo mudam. Botões, nome do perfil e o resto ficam como estão.",
        "Only the settings below change. Buttons, profile name and everything else stay as they are.";
    RestoreNothing => "O mouse já tem estas configurações.", "The mouse already has these settings.";
    RestoreOtherProfile => "Este backup é do perfil\u{a0}{} e será aplicado ao perfil\u{a0}{}.",
        "This backup is from profile\u{a0}{} and will be applied to profile\u{a0}{}.";
    RestoreReadFailed => "Não foi possível comparar este backup com o mouse. Tente de novo.",
        "Couldn't compare this backup with the mouse. Try again.";
    RestoreChanged => "O mouse mudou desde a comparação e nada foi salvo. Confira as diferenças de novo.",
        "The mouse changed since the comparison. Nothing was saved; check the differences again.";
    ColSetting => "Configuração", "Setting";
    ColOnMouse => "No mouse", "On the mouse";
    ColInBackup => "No backup", "In the backup";
    RestoreOne => "Restaurar 1 configuração", "Restore 1 setting";
    RestoreMany => "Restaurar {} configurações", "Restore {} settings";
    RestoreDiffA11y => "{}: {} no mouse, {} no backup", "{}: {} on the mouse, {} in the backup";
    FieldStages => "Número de estágios", "Number of stages";
    FieldActive => "Estágio ativo", "Active stage";
    FieldDebouncePress => "Atraso do clique ao pressionar", "Click delay on press";
    FieldDebounceRelease => "Atraso do clique ao soltar", "Click delay on release";
    FieldSleep => "Repouso", "Sleep";

    FieldSensorMode => "Modo do sensor a {} Hz", "Sensor mode at {} Hz";
    FieldUnknown => "Campo {}", "Field {}";
    HzValue => "{} Hz", "{} Hz";
    StagesOne => "1 estágio", "1 stage";
    StagesValue => "{} estágios", "{} stages";

    // About page
    AboutTitle => "Sobre", "About";
    AboutDesc => "Versão, privacidade e o que o rvt guarda no seu computador.",
        "Version, privacy and what rvt keeps on your computer.";
    AppCard => "rvt", "rvt";
    Version => "Versão {}", "Version {}";
    PrivacyGroup => "Privacidade", "Privacy";
    NoNetwork => "Sem rede", "No network";
    NoNetworkSub => "Nada sai do seu computador.", "Nothing leaves your computer.";
    NoLogin => "Sem login", "No login";
    NoLoginSub => "Sem conta e sem senha.", "No account and no password.";
    NoTelemetry => "Sem telemetria", "No telemetry";
    NoTelemetrySub => "Nenhum dado de uso é coletado.", "No usage data is collected.";
    Privacy => "O rvt só fala com o mouse, pelo USB. Ele também confere se o app A HUB está aberto, sem guardar nada.",
        "rvt only talks to the mouse, over USB. It also checks whether the A HUB app is open, and stores nothing.";
    AboutMouseGroup => "Mouse", "Mouse";
    AboutModel => "Modelo", "Model";
    AboutFirmware => "Firmware", "Firmware";
    FilesCard => "Arquivos que o rvt guarda", "Files rvt keeps";
    FilesHelp => "Esta janela não salva arquivos em nenhum outro lugar.", "This window doesn't save files anywhere else.";
    FileBackups => "Backups do perfil, salvos antes de cada alteração no mouse e quando você pede.",
        "Profile backups, saved before every change to the mouse and when you ask.";
    FilePrefs => "Idioma, tema e tamanho da janela.", "Language, theme and window size.";
    PrefsTitle => "Preferências", "Preferences";
    PrefsDesc => "O idioma e a aparência desta janela.", "This window's language and appearance.";
    AppearanceGroup => "Aparência", "Appearance";
    PrefsWhere => "Estas escolhas e o tamanho da janela ficam guardados neste computador, em:",
        "These choices and the window's size are kept on this computer, in:";
    Language => "Idioma", "Language";
    Theme => "Tema", "Theme";
    ThemeSystem => "Sistema", "System";
    ThemeLight => "Claro", "Light";
    ThemeDark => "Escuro", "Dark";
    PrefsSaveFailed => "Não foi possível salvar a preferência. Ela vale só até você fechar a janela.",
        "Couldn't save the preference. It lasts only until the window closes.";
    CreditsCard => "Créditos", "Credits";
    Credits => "Primeiro a documentar o protocolo do mouse. Licença MIT.", "First to document the mouse's protocol. MIT license.";
    CreditFont => "A fonte desta janela. Licença {}.", "This window's typeface. {} license.";
    CreditRvt => "Código aberto. Licença MIT.", "Open source. MIT license.";

    // Navigation and top bar (profiles, macros, receiver)
    NavMacros => "Macros", "Macros";
    NavProfiles => "Perfis", "Profiles";
    NavReceiver => "Receptor", "Receiver";
    ProfileLine => "Perfil {} · {}", "Profile {} · {}";
    ReadListFailed => "Não foi possível ler a lista do mouse. Clique em Atualizar para tentar de novo.",
        "Couldn't read the list from the mouse. Click Refresh to try again.";
    Reading => "Lendo…", "Reading…";
    Rename => "Renomear", "Rename";
    Done => "Concluir", "Done";
    ByteCounter => "{} de {} bytes", "{} of {} bytes";
    NameEmpty => "O nome precisa de pelo menos um caractere.", "The name needs at least one character.";
    NameControl => "O nome não pode ter quebras de linha nem outros caracteres de controle.",
        "The name can't contain line breaks or other control characters.";
    NameCut => "O mouse aceita até 16 bytes: o nome fica “{}”.", "The mouse accepts up to 16 bytes: the name becomes “{}”.";
    NameWasCut => "O nome foi cortado para caber em 16 bytes.", "The name was cut to fit in 16 bytes.";

    // Buttons page
    SlotsHelp => "Escolha um botão para mudar o que ele faz. Vale depois de aplicar.",
        "Choose a button to change what it does. Takes effect when you apply.";
    RestoreDefault => "Restaurar padrão", "Restore default";
    RestoreDefaultA11y => "Restaurar a função padrão de “{}”", "Restore the default function of “{}”";
    RestoreDefaultManyA11y => "Restaurar a função padrão de {}", "Restore the default function of {}";
    RulesBlockApply => "Corrija as funções dos botões marcadas na página Botões antes de aplicar.",
        "Fix the button functions marked on the Buttons page before applying.";
    RuleLeftClick => "Pelo menos um botão precisa continuar como clique esquerdo.", "At least one button has to stay a left click.";
    RuleWheelOff => "Funções de roda só cabem nos botões da roda.", "Wheel functions only fit the wheel buttons.";
    RuleWheelOnly => "Os botões da roda só aceitam funções de roda ou o padrão.", "The wheel buttons only take wheel functions or the default.";
    RuleMacroNumber => "A macro {} não existe: o mouse tem as macros 1 a 12.", "Macro {} doesn't exist: the mouse has macros 1 to 12.";
    RuleMacroMissing => "A macro {} não existe no mouse. Crie-a na página Macros ou escolha outra função.",
        "Macro {} doesn't exist on the mouse. Create it on the Macros page or choose another function.";
    RuleMacroEmpty => "A macro {} não tem eventos. Adicione eventos a ela ou escolha outra função.",
        "Macro {} has no events. Add events to it or choose another function.";
    FnKey => "Tecla {}", "Key {}";
    FnCombo => "Combinação {}", "Combination {}";
    FnKeys => "Teclas {}", "Keys {}";
    FnMedia => "Mídia: {}", "Media: {}";
    FnMacro => "Macro {}", "Macro {}";
    FnMacroNamed => "Macro {} · {}", "Macro {} · {}";
    FnDisabled => "Desativado", "Disabled";
    FnDisabledNote => "O botão não faz nada.", "The button does nothing.";
    FnDpiCycleUp => "Ciclo de DPI para cima", "Cycle DPI stages up";
    FnDpiCycleDown => "Ciclo de DPI para baixo", "Cycle DPI stages down";
    FnSniper => "Modo sniper", "Sniper mode";
    FnSniperNote => "Reduz o DPI enquanto o botão estiver pressionado.", "Lowers the DPI while the button is held.";
    FnFire => "Disparo rápido", "Rapid fire";
    FnFireNote => "Repete o clique esquerdo enquanto o botão estiver pressionado.", "Repeats the left click while the button is held.";
    FnNextProfile => "Próximo perfil", "Next profile";
    FnNextReceiver => "Próximo receptor", "Next receiver";
    FnSpecialOther => "Função especial {}", "Special function {}";
    FnDeviceOther => "Função do mouse {}", "Mouse function {}";
    FnDefaultIs => "Padrão: {}", "Default: {}";
    FnDefaultNote => "A função de fábrica deste botão.", "This button's factory function.";
    WheelUp => "Rolar para cima", "Scroll up";
    WheelDown => "Rolar para baixo", "Scroll down";
    WheelLeft => "Rolar para a esquerda", "Scroll left";
    WheelRight => "Rolar para a direita", "Scroll right";
    WheelShortUp => "Para cima", "Up";
    WheelShortDown => "Para baixo", "Down";
    WheelShortLeft => "Esquerda", "Left";
    WheelShortRight => "Direita", "Right";
    WheelSidewaysNote => "Esquerda e direita: salvas como no app do fabricante, ainda não testadas num mouse.",
        "Left and right: saved as the vendor's app does, not yet tried on a mouse.";

    // Function picker
    PickerTitle => "Função de “{}”", "Function of “{}”";
    PickerNow => "Agora: {}", "Now: {}";
    PickerNowDefault => "Agora: o padrão ({})", "Now: the default ({})";
    CatMouse => "Mouse", "Mouse";
    CatWheel => "Roda", "Wheel";
    CatKeyboard => "Teclado", "Keyboard";
    CatCombo => "Combinação", "Combination";
    CatMedia => "Mídia", "Media";
    CatDpi => "DPI", "DPI";
    CatFunctions => "Funções", "Functions";
    CatMacro => "Macro", "Macro";
    CatDisabled => "Desativado", "Disabled";
    CatDefault => "Padrão", "Default";
    ListenIdle => "Clique aqui e pressione uma tecla", "Click here and press a key";
    ListenActive => "Pressione uma tecla…", "Press a key…";
    ListenPrivacy => "Só as teclas pressionadas nesta janela são lidas.", "Only keys pressed in this window are read.";
    KeySearch => "Buscar tecla", "Search keys";
    KeySearchHint => "Buscar tecla", "Search keys";
    KeySearchNone => "Nenhuma tecla com esse nome.", "No key with that name.";
    ComboHelp => "Ative os modificadores e escolha uma ou duas teclas. Sem modificador, até três teclas juntas.",
        "Turn on the modifiers and choose one or two keys. Without a modifier, up to three keys together.";
    ComboKey => "Tecla {}: {}", "Key {}: {}";
    ComboKeyEmpty => "Tecla {}: clique e pressione", "Key {}: click and press";
    ComboClear => "Limpar teclas", "Clear keys";
    ComboNeedsKey => "Escolha pelo menos uma tecla.", "Choose at least one key.";
    ComboThirdDropped => "Com modificador, o mouse aceita só duas teclas: a terceira fica de fora.",
        "With a modifier, the mouse accepts only two keys: the third one is left out.";
    UseCombo => "Usar esta combinação", "Use this combination";
    PickerNoMacros => "Nenhuma macro no mouse ainda. Crie uma na página Macros.", "No macros on the mouse yet. Create one on the Macros page.";
    MacroNoEventsNote => "Sem eventos: adicione eventos antes de usar.", "No events: add events before using it.";
    ModCtrl => "Ctrl", "Ctrl";
    ModShift => "Shift", "Shift";
    ModAlt => "Alt", "Alt";
    ModWin => "Win", "Win";
    KeySpace => "Espaço", "Space";
    KeyKeypad => "Teclado numérico {}", "Keypad {}";
    KeyLCtrl => "Ctrl esquerdo", "Left Ctrl";
    KeyLShift => "Shift esquerdo", "Left Shift";
    KeyLAlt => "Alt esquerdo", "Left Alt";
    KeyLWin => "Win esquerdo", "Left Win";
    KeyRCtrl => "Ctrl direito", "Right Ctrl";
    KeyRShift => "Shift direito", "Right Shift";
    KeyRAlt => "Alt direito", "Right Alt";
    KeyRWin => "Win direito", "Right Win";
    // The extra keys of ISO layouts, and the power key.
    KeyIsoHash => "Tecla # extra", "Extra # key";
    KeyIsoBackslash => "Tecla \\ extra", "Extra \\ key";
    KeyPower => "Ligar/desligar", "Power";
    MediaPlayPause => "Reproduzir ou pausar", "Play or pause";
    MediaNext => "Próxima faixa", "Next track";
    MediaPrevious => "Faixa anterior", "Previous track";
    MediaStop => "Parar", "Stop";
    MediaMute => "Sem som", "Mute";
    MediaVolumeUp => "Aumentar volume", "Volume up";
    MediaVolumeDown => "Diminuir volume", "Volume down";
    MediaCalculator => "Calculadora", "Calculator";
    MediaMail => "E-mail", "Email";
    MediaPlayer => "Player de mídia", "Media player";
    MediaMyComputer => "Este computador", "This computer";
    MediaBrowserHome => "Página inicial do navegador", "Browser home";
    MediaSearch => "Pesquisar", "Search";
    MediaBrowserBack => "Voltar no navegador", "Browser back";
    MediaBrowserForward => "Avançar no navegador", "Browser forward";
    MediaBrowserStop => "Parar o carregamento", "Browser stop";
    MediaBrowserRefresh => "Recarregar a página", "Browser refresh";
    MediaBrowserFavorites => "Favoritos do navegador", "Browser favorites";
    MediaUnknown => "uso {}", "usage {}";

    // Profiles page
    ProfilesTitle => "Perfis", "Profiles";
    ProfilesDesc => "Até oito conjuntos de configurações e botões, guardados no mouse.",
        "Up to eight sets of settings and buttons, kept on the mouse.";
    ProfilesCard => "Perfis no mouse", "Profiles on the mouse";
    ProfilesCount => "{} de {} perfis.", "{} of {} profiles.";
    ProfilesFull => "Apague um perfil para criar outro.", "Delete a profile to create another.";
    ProfilesHelp => "As mudanças nesta página valem na hora, sem Aplicar.", "Changes on this page take effect at once, without Apply.";
    ProfilesLoading => "Lendo os perfis do mouse…", "Reading the profiles from the mouse…";
    ProfilesReadFailed => "Não foi possível ler os perfis do mouse.", "Couldn't read the profiles from the mouse.";
    ProfileActive => "Em uso", "In use";
    UseProfile => "Usar", "Use";
    UseProfileA11y => "Usar o perfil {} “{}”", "Use profile {} “{}”";
    RenameProfileA11y => "Renomear o perfil {} “{}”", "Rename profile {} “{}”";
    DeleteProfileA11y => "Apagar o perfil {} “{}”", "Delete profile {} “{}”";
    UseProfileNoNameA11y => "Usar o perfil {}", "Use profile {}";
    RenameProfileNoNameA11y => "Renomear o perfil {}", "Rename profile {}";
    DeleteProfileNoNameA11y => "Apagar o perfil {}", "Delete profile {}";
    NewProfile => "Novo perfil", "New profile";
    TaskSwitching => "Trocando de perfil e esperando o mouse salvar…", "Switching profiles and waiting for the mouse to save…";
    TaskCreating => "Criando o perfil…", "Creating the profile…";
    TaskRenaming => "Renomeando o perfil…", "Renaming the profile…";
    TaskDeleting => "Apagando o perfil e esperando o mouse salvar…", "Deleting the profile and waiting for the mouse to save…";
    SwitchedTo => "O mouse está no perfil\u{a0}{}.", "The mouse is on profile\u{a0}{}.";
    ProfileCreated => "Perfil {} “{}” criado.", "Profile {} “{}” created.";
    ProfileRenamed => "Perfil {} renomeado para “{}”.", "Profile {} renamed to “{}”.";
    ProfileDeleted => "Perfil {} apagado. Um backup dele foi salvo antes.", "Profile {} deleted. A backup of it was saved first.";
    BackOnProfileOne => "O mouse voltou ao perfil\u{a0}1.", "The mouse is back on profile\u{a0}1.";
    SwitchFailed => "Não foi possível trocar de perfil. Clique em Atualizar e tente de novo.",
        "Couldn't switch profiles. Click Refresh and try again.";
    CreateFailed => "Não foi possível criar o perfil. Clique em Atualizar para ver o que ficou no mouse.",
        "Couldn't create the profile. Click Refresh to see what the mouse holds now.";
    RenameFailed => "Não foi possível renomear o perfil. Clique em Atualizar e tente de novo.",
        "Couldn't rename the profile. Click Refresh and try again.";
    DeleteFailed => "Não foi possível apagar o perfil por completo. Clique em Atualizar para ver o que ficou no mouse.",
        "Couldn't delete the profile completely. Click Refresh to see what the mouse holds now.";
    SwitchFailedHere => "Não foi possível trocar de perfil.", "Couldn't switch profiles.";
    CreateFailedHere => "Não foi possível criar o perfil.", "Couldn't create the profile.";
    RenameFailedHere => "Não foi possível renomear o perfil.", "Couldn't rename the profile.";
    DeleteFailedHere => "Não foi possível apagar o perfil por completo.", "Couldn't delete the profile completely.";
    SwitchPendingTitle => "Aplicar as alterações antes de trocar?", "Apply your changes before switching?";
    SwitchPendingBody => "As {} alterações pendentes do perfil\u{a0}{} não passam para o perfil\u{a0}{}.",
        "The {} unsaved changes on profile\u{a0}{} don't carry over to profile\u{a0}{}.";
    SwitchPendingBodyOne => "A alteração pendente do perfil\u{a0}{} não passa para o perfil\u{a0}{}.",
        "The unsaved change on profile\u{a0}{} doesn't carry over to profile\u{a0}{}.";
    ApplyAndSwitch => "Aplicar e trocar", "Apply and switch";
    DiscardAndSwitch => "Descartar e trocar", "Discard and switch";
    CreateTitle => "Criar o perfil {}", "Create profile {}";
    RenameTitle => "Renomear o perfil {}", "Rename profile {}";
    ProfileNameLabel => "Nome", "Name";
    ProfileNameHint => "Por exemplo: Jogos", "For example: Games";
    CopyCurrent => "Copiar as configurações do perfil atual", "Copy the current profile's settings";
    CopyCurrentHelp => "Copia DPI, desempenho, sensor, energia e os dez botões do perfil\u{a0}{}. O nome não é copiado.",
        "Copies DPI, performance, sensor, power and the ten buttons of profile\u{a0}{}. The name isn't copied.";
    CreateProfileButton => "Criar perfil", "Create profile";
    DeleteTitle => "Apagar o perfil {} “{}”?", "Delete profile {} “{}”?";
    DeleteTitleNoName => "Apagar o perfil {}?", "Delete profile {}?";
    DeleteBody => "O mouse apaga o nome e redefine as configurações e os botões deste perfil para o padrão de fábrica. Antes disso, o rvt salva um backup do perfil.",
        "The mouse clears the name and resets this profile's settings and buttons to the factory defaults. Before that, rvt saves a backup of the profile.";
    DeleteActive => "Este é o perfil ativo: o mouse passa para o perfil\u{a0}1 antes de apagá-lo.",
        "This is the active profile: the mouse moves to profile\u{a0}1 before it is deleted.";
    DeleteBackupDemo => "No modo de demonstração o backup fica só na memória.", "In demo mode the backup stays in memory only.";
    DeleteProfileButton => "Apagar perfil", "Delete profile";

    // Macros page
    MacrosTitle => "Macros", "Macros";
    MacrosDesc => "Sequências de teclas e cliques que um botão pode reproduzir.",
        "Sequences of keys and clicks that a button can play.";
    MacrosLoading => "Lendo as macros do mouse…", "Reading the macros from the mouse…";
    MacrosLoadFailed => "Não foi possível ler as macros do mouse.", "Couldn't read the macros from the mouse.";
    MacroN => "Macro {}", "Macro {}";
    MacroDamagedShort => "Danificada", "Damaged";
    MacroDamagedSub => "Não é possível ler esta macro", "This macro can't be read";
    MacroUnsavedNote => "alterações não salvas", "unsaved changes";
    EventsOne => "1 evento", "1 event";
    EventsMany => "{} eventos", "{} events";
    MacrosOnMouse => "Macros no mouse", "Macros on the mouse";
    NewMacro => "Nova macro", "New macro";
    MacrosUsed => "{} de {} posições usadas. Cada macro guarda até {} bytes.", "{} of {} positions used. Each macro holds up to {} bytes.";
    MacrosFull => "As {} posições estão em uso: apague uma macro para criar outra. Cada macro guarda até {} bytes.",
        "All {} positions are in use: delete a macro to create another. Each macro holds up to {} bytes.";
    BackToMacros => "Voltar para Macros", "Back to Macros";
    GeneralGroup => "Geral", "General";
    MacroReplace => "Substituir por uma nova", "Replace with a new one";
    MacroDamaged => "O mouse tem um nome nesta posição, mas o conteúdo não é uma macro. Substitua por uma nova ou apague.",
        "The mouse has a name in this position, but its contents aren't a macro. Replace it with a new one or delete it.";
    MacroDefaultName => "Macro {}", "Macro {}";
    MacroName => "Nome", "Name";
    MacroNameHint => "Obrigatório", "Required";
    MacroNameBytes => "Nome: {} de {} bytes", "Name: {} of {} bytes";
    MacroPlay => "Reprodução", "Playback";
    PlayRepeat => "Repetir", "Repeat";
    PlayToggleShort => "Alternar", "Toggle";
    PlayHeldShort => "Enquanto segurar", "While held";
    PlayOnce => "Uma vez", "Once";
    PlayRepeatN => "{} vezes", "{} times";
    PlayToggle => "Liga e desliga a cada clique", "On and off with each click";
    PlayHeld => "Enquanto segurar", "While held";
    RepeatTimes => "Número de repetições", "Number of repeats";
    RepeatTimesUnit => "vezes", "times";
    RepeatTimeUnit => "vez", "time";
    ToggleNote => "Neste modo, uma espera de 0\u{a0}ms é salva como 20\u{a0}ms.", "In this mode, a wait of 0\u{a0}ms is saved as 20\u{a0}ms.";
    MacroEvents => "Eventos", "Events";
    MacroNoEvents => "Nenhum evento ainda. Grave ou adicione eventos abaixo.", "No events yet. Record or add events below.";
    EvKeyDown => "Tecla pressiona", "Key down";
    EvKeyUp => "Tecla solta", "Key up";
    EvButtonDown => "Botão pressiona", "Button down";
    EvButtonUp => "Botão solta", "Button up";
    EvWheel => "Roda", "Wheel";
    EvMove => "Movimento", "Movement";
    EvPointer => "Ponteiro", "Pointer";
    EvRaw => "Código", "Code";
    EvKindKey => "Tecla", "Key";
    EvKindClick => "Clique", "Click";
    EvPress => "Pressionar", "Press";
    EvRelease => "Soltar", "Release";
    EvActionA11y => "Ação do evento {}", "Action of event {}";
    EvButtonA11y => "Botão do evento {}", "Button of event {}";
    EvDirectionA11y => "Direção do evento {}", "Direction of event {}";
    EvWaitA11y => "Espera depois do evento {}", "Wait after event {}";
    MsUnit => "ms", "ms";
    MoveUpA11y => "Subir o evento {}", "Move event {} up";
    MoveDownA11y => "Descer o evento {}", "Move event {} down";
    RemoveEventA11y => "Remover o evento {}", "Remove event {}";
    MouseLeft => "Esquerdo", "Left";
    MouseRight => "Direito", "Right";
    MouseMiddle => "Meio", "Middle";
    MouseBack => "Voltar", "Back";
    MouseForward => "Avançar", "Forward";
    AddEvent => "Adicionar evento", "Add event";
    RecordingGroup => "Gravação", "Recording";
    Record => "Gravar", "Record";
    RecordStop => "Parar gravação", "Stop recording";
    RecordStopShort => "Parar", "Stop";
    RecordingNotice => "Gravando… Esc para parar", "Recording… Esc to stop";
    RecordAreaIdle => "Clique em Gravar e use o teclado e o mouse aqui.", "Click Record, then use the keyboard and mouse here.";
    RecordAreaActive => "Teclas e cliques nesta área entram na macro.", "Keys and clicks in this area go into the macro.";
    RecordFull => "Limite de 4.080 bytes atingido: novos eventos não entram.", "The 4,080-byte limit is reached: new events are left out.";
    RecordPrivacy => "Grava teclas, cliques e o tempo entre eles. Só capta o que acontece nesta janela, e só durante a gravação.",
        "Records keys, clicks and the time between them. Only what happens in this window is captured, and only while recording.";
    MacroSize => "Tamanho: {} de {} bytes", "Size: {} of {} bytes";
    MacroTooBig => "A macro passa do limite de {} bytes do mouse. Remova eventos.", "The macro is over the mouse's {}-byte limit. Remove events.";
    MacroNameProblem => "Dê um nome à macro para salvá-la.", "Name the macro to save it.";
    MacroInvalidShort => "A macro tem um valor que o mouse não aceita. Revise as esperas e as repetições.",
        "The macro has a value the mouse doesn't accept. Check the waits and repeats.";
    SaveToMouse => "Salvar no mouse", "Save to mouse";
    DiscardMacro => "Descartar alterações", "Discard changes";
    KeepEditing => "Continuar editando", "Keep editing";
    EventKeyTitle => "Tecla do evento {}", "Key of event {}";
    MacroWriting => "Salvando a macro no mouse…", "Saving the macro to the mouse…";
    MacroDeleting => "Apagando a macro no mouse…", "Deleting the macro on the mouse…";
    MacroVerifying => "Conferindo: o mouse leva 4 segundos para salvar a macro…", "Checking: the mouse takes 4 seconds to save the macro…";
    MacroRetrying => "A macro não ficou no mouse. Salvando de novo (tentativa {} de 3)…",
        "The macro didn't stay on the mouse. Saving it again (attempt {} of 3)…";
    MacroSaved => "Macro {} salva no mouse.", "Macro {} saved to the mouse.";
    MacroSavedAttempt => "Ficou na tentativa {} de 3.", "It held on attempt {} of 3.";
    MacroDeleted => "Macro {} apagada.", "Macro {} deleted.";
    MacroUser => "perfil {} “{}” · {}", "profile {} “{}” · {}";
    MacroUserNoName => "perfil {} · {}", "profile {} · {}";
    MacroInUse => "A macro {} é usada por: {}. Dê outra função a esses botões antes de apagá-la.",
        "Macro {} is used by: {}. Give those buttons another function before deleting it.";
    MacroInUseEmpty => "A macro {} é usada por: {}. Uma macro sem eventos não pode ficar num botão: adicione eventos ou mude esses botões.",
        "Macro {} is used by: {}. A macro without events can't stay on a button: add events or change those buttons.";
    MacroDidNotHold => "A macro {} não ficou no mouse depois de 3 tentativas. Aproxime o mouse do receptor e salve de novo.",
        "Macro {} didn't stay on the mouse after 3 attempts. Bring the mouse closer to the receiver and save again.";
    MacroAsleep => "O mouse parou de responder ao salvar a macro {}. Mexa o mouse e salve de novo para reparar a posição.",
        "The mouse stopped answering while saving macro {}. Move it and save again to repair the position.";
    MacroInvalid => "A macro {} não pode ser salva como está. Revise o nome e os eventos.",
        "Macro {} can't be saved as it is. Check the name and the events.";
    MacroWriteFailed => "Não foi possível salvar a macro {} e a posição pode ter ficado pela metade. Salve de novo para reparar.",
        "Saving macro {} failed and the position may be half written. Save again to repair it.";
    DeleteMacroTitle => "Apagar a macro {} “{}”?", "Delete macro {} “{}”?";
    DeleteMacroBody => "A posição fica vazia no mouse. Isso não pode ser desfeito. Uma macro usada por algum botão não pode ser apagada: troque antes a função desse botão.",
        "The position becomes empty on the mouse. This can't be undone. A macro that a button uses can't be deleted: give that button another function first.";
    DeleteMacroButton => "Apagar macro", "Delete macro";
    LeaveMacroTitle => "Descartar as alterações da macro?", "Discard the macro changes?";
    LeaveMacroBody => "A macro {} tem alterações que ainda não foram salvas no mouse.", "Macro {} has changes that haven't been saved to the mouse.";

    // Receiver page and pairing
    ReceiverTitle => "Receptor", "Receiver";
    ReceiverDesc => "O receptor 2,4 GHz e o pareamento do mouse com ele.", "The 2.4 GHz receiver and pairing the mouse with it.";
    ReceiverCard => "Receptor conectado", "Connected receiver";
    ReceiverStatusCard => "Estado do receptor", "Receiver status";
    ReceiverReadAgain => "Ler o receptor de novo", "Read receiver again";
    ReceiverLink => "Conexão", "Connection";
    ReceiverFirmware => "Firmware do receptor", "Receiver firmware";
    ReceiverVersions => "{} · {}", "{} · {}";
    ReceiverNoVersions => "Não informado", "Not reported";
    ReceiverNoVersionsWhy => "O mouse está no cabo ou o receptor não respondeu.", "The mouse is on its cable or the receiver didn't answer.";
    ReceiverMode => "Modo", "Mode";
    ReceiverAddress => "Endereço de rádio", "Radio address";
    ModeNormal => "Normal", "Normal";
    ModePairing => "Pareamento", "Pairing";
    ModeOther => "Desconhecido ({})", "Unknown ({})";
    PairGroup => "Pareamento", "Pairing";
    PairCard => "Parear o mouse com o receptor", "Pair the mouse with the receiver";
    PairCardBody => "Faz o receptor aceitar este mouse com um novo endereço de rádio, como o app do fabricante faz. Use quando o mouse não se conectar mais pelo receptor.",
        "Makes the receiver accept this mouse with a new radio address, as the vendor's app does. Use it when the mouse no longer links through the receiver.";
    PairOpen => "Parear…", "Pair…";
    PairTitle => "Parear o mouse com o receptor", "Pair the mouse with the receiver";
    PairDemo => "Modo de demonstração: o pareamento usa um receptor simulado.", "Demo mode: pairing uses a simulated receiver.";
    PairRiskLead => "Ainda não testado em hardware real", "Not yet tried on real hardware";
    PairRisk => "Se o pareamento parar no meio, o mouse perde a conexão sem fio até ser pareado de novo. Pelo cabo USB ele continua funcionando.",
        "If pairing stops half way, the mouse loses its wireless connection until it is paired again. On the USB cable it keeps working.";
    PairTypeHere => "Digite aqui", "Type here";
    PairRequirements => "Antes de começar: deixe só um receptor Rapoo conectado e desconecte o cabo USB do mouse.",
        "Before you start: leave only one Rapoo receiver plugged in and unplug the mouse's USB cable.";
    PairChecking => "Conferindo o receptor…", "Checking the receiver…";
    PairCheckOneReceiver => "Um receptor conectado", "One receiver plugged in";
    PairCheckNoCable => "Nenhum cabo USB no mouse", "No USB cable on the mouse";
    PairCheckNormalMode => "Receptor em modo normal", "Receiver in normal mode";
    PairCurrentAddress => "Endereço de rádio atual", "Current radio address";
    PairNoReceiver => "Nenhum receptor encontrado. Conecte o receptor 2,4 GHz.",
        "No receiver found. Plug in the 2.4 GHz receiver.";
    PairSeveralReceivers => "Há mais de um receptor Rapoo conectado. Deixe só um.",
        "More than one Rapoo receiver is plugged in. Leave only one.";
    PairCableIn => "O mouse está no cabo USB. Desconecte o cabo.", "The mouse is on its USB cable. Unplug the cable.";
    PairAlreadyPairing => "O receptor já está em modo de pareamento. Desconecte o receptor e conecte de novo.",
        "The receiver is already in pairing mode. Unplug the receiver and plug it in again.";
    PairCheckFailed => "Não foi possível conferir o receptor. Desconecte o receptor e conecte de novo.",
        "Couldn't check the receiver. Unplug it and plug it in again.";
    PairCheckAgain => "Conferir de novo", "Check again";
    PairTypeWord => "Para confirmar, digite “{}”:", "To confirm, type “{}”:";
    PairStart => "Iniciar pareamento", "Start pairing";
    PairNow => "Agora, no mouse:", "Now, on the mouse:";
    PairNowBody => "Desligue e ligue o mouse e segure os botões esquerdo, do meio e direito juntos por 3 segundos.",
        "Switch the mouse off and on, then hold the left, middle and right buttons together for 3 seconds.";
    PairWaitLabel => "Tempo de espera pelo mouse", "Time waiting for the mouse";
    PairSecondsRest => "s de {} s", "s of {} s";
    PairSeconds => "{} s de {} s", "{} s of {} s";    StepEntering => "Pondo o receptor em modo de pareamento…", "Putting the receiver in pairing mode…";
    StepWaiting => "Receptor esperando o mouse com o novo endereço.", "Receiver waiting for the mouse with the new address.";
    StepLost => "O receptor saiu do USB. Esperando ele voltar…", "The receiver dropped off USB. Waiting for it to come back…";
    StepBack => "O receptor voltou. Continuando…", "The receiver is back. Carrying on…";
    StepChecking => "Receptor de volta ao modo normal. Conferindo o endereço guardado…", "Receiver back in normal mode. Checking the stored address…";
    StepRecovering => "Tirando o receptor do modo de pareamento…", "Taking the receiver out of pairing mode…";
    PairNoClose => "Não feche a janela agora. Se ela for fechada, o rvt primeiro tira o receptor do modo de pareamento.",
        "Don't close the window now. If it is closed, rvt takes the receiver out of pairing mode first.";
    PairClosing => "A janela fecha assim que o receptor sair do modo de pareamento.", "The window closes as soon as the receiver leaves pairing mode.";
    PairDoneTitle => "Mouse pareado", "Mouse paired";
    PairStoppedTitle => "O pareamento parou", "Pairing stopped";
    PairStuckTitle => "O receptor ficou em modo de pareamento", "The receiver is still in pairing mode";
    PairUnfinishedTitle => "O pareamento não terminou", "Pairing didn't finish";
    PairDone => "O receptor guardou o novo endereço.", "The receiver kept the new address.";
    PairNewAddress => "Novo endereço de rádio", "New radio address";
    PairDoneNote => "Mexa o mouse para conferir se ele responde pelo receptor.", "Move the mouse to check that it answers through the receiver.";
    PairFailedAgain => "O receptor está em modo normal. Confira o mouse e tente de novo.",
        "The receiver is in normal mode. Check the mouse and try again.";
    PairFailedExit => "O receptor pode ter ficado em modo de pareamento. Clique em Sair do modo de pareamento antes de tentar de novo.",
        "The receiver may still be in pairing mode. Click Leave pairing mode before trying again.";
    PairFailedUnplug => "Desconecte o receptor, conecte de novo e clique em Tentar de novo.",
        "Unplug the receiver, plug it back in and click Try again.";
    PairWorkerGone => "A parte do programa que fala com o receptor parou. Feche esta janela e abra o rvt de novo.",
        "The part of the program that talks to the receiver stopped. Close this dialog and open rvt again.";
    PairCableStillWorks => "Pelo cabo USB, o mouse continua funcionando.", "On the USB cable the mouse keeps working.";
    PairExitButton => "Sair do modo de pareamento", "Leave pairing mode";
    PairExiting => "Tirando o receptor do modo de pareamento…", "Taking the receiver out of pairing mode…";
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(s: &str) -> usize {
        s.matches("{}").count()
    }

    #[test]
    fn every_key_has_both_languages() {
        for &k in ALL {
            for text in [k.pt(), k.en()] {
                assert!(!text.trim().is_empty(), "{k:?} is empty");
                assert_eq!(text, text.trim(), "{k:?} has stray spaces");
                assert!(!text.contains("  "), "{k:?} has a double space");
            }
            assert_eq!(placeholders(k.pt()), placeholders(k.en()), "{k:?}: placeholders differ");
        }
    }

    #[test]
    fn sentence_case_everywhere() {
        // A word after the first that starts with a capital must be a name or acronym.
        let allowed = [
            "DPI", "X", "Y", "Hz", "USB", "GHz", "Rapoo", "VT", "VT7", "MAX", "A", "HUB", "Core", "MIT", "LED",
            // button names quoted in a sentence
            "Atualizar", "Refresh", "Restaurar", "Restore", "Aplicar", "Apply", "Gravar", "Record", "Parar", "Stop",
            "Sair", "Leave", "Tentar", "Try",
            // key names, shortcuts and page names
            "Ctrl", "Shift", "Alt", "Win", "Esc", "F5", "Ctrl+S", "Macros", "Botões", "Buttons", "Perfis", "Profiles",
            "Preferências", "Preferences",
        ];
        for &k in ALL {
            for text in [k.pt(), k.en()] {
                for sentence in text.split(['.', ';', ':']) {
                    for word in sentence.split_whitespace().skip(1) {
                        let w = word.trim_matches(|c: char| !c.is_alphanumeric());
                        if w.chars().next().is_some_and(char::is_uppercase) {
                            assert!(allowed.contains(&w), "{k:?}: \"{w}\" in \"{text}\" breaks sentence case");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn portuguese_is_not_english() {
        let same = ALL.iter().filter(|k| k.pt() == k.en()).count();
        // Names, units and numbers may coincide; prose must not.
        assert!(same < ALL.len() / 5, "{same} of {} strings are identical", ALL.len());
    }

    #[test]
    fn fill_and_decimals() {
        assert_eq!(Lang::Pt.fill(S::ApplyMany, &["3"]), "Aplicar 3 alterações");
        assert_eq!(Lang::En.fill(S::Applying, &["2", "5"]), "Saving to the mouse: 2 of 5");
        assert_eq!(Lang::Pt.tenths(7), "0,7");
        assert_eq!(Lang::En.tenths(17), "1.7");
        assert_eq!(Lang::Pt.tenths(-5), "-0,5");
        assert_eq!(Lang::from_code("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::from_code("en-US"), Some(Lang::En));
        assert_eq!(Lang::from_code("de-DE"), None);
        assert_eq!(Lang::Pt.int(4080), "4.080");
        assert_eq!(Lang::En.int(4080), "4,080");
        assert_eq!(Lang::Pt.int(65533), "65.533");
        assert_eq!(Lang::Pt.int(999), "999");
        assert_eq!(Lang::En.int(1_000_000), "1,000,000");
    }

    #[test]
    fn every_placeholder_is_filled_by_its_caller() {
        // The new strings that take two values say so in both languages.
        for k in [S::ProfileLine, S::ByteCounter, S::MacroSize, S::FnMacroNamed, S::ComboKey, S::ProfileCreated] {
            assert_eq!(placeholders(k.pt()), 2, "{k:?}");
        }
        assert_eq!(Lang::Pt.fill(S::MacroSize, &[&Lang::Pt.int(52), &Lang::Pt.int(4080)]), "Tamanho: 52 de 4.080 bytes");
    }

    /// "Gravar" is only for recording a macro: what writes to the mouse says "salvar".
    #[test]
    fn writing_to_the_mouse_is_saving() {
        let writes = [
            S::ApplyingStart, S::ApplyingBackup, S::Applying, S::NotConfirmed, S::Unconfirmable, S::Mismatch,
            S::MismatchUnknown, S::WriteAsleep, S::WriteRejected, S::WriteInvalid, S::WriteIo, S::WriteProfileChanged,
            S::ClosingAfterWrite, S::MacroWriting, S::MacroRetrying, S::MacroAsleep, S::MacroInvalid, S::MacroWriteFailed,
        ];
        for k in writes {
            assert!(!k.pt().to_lowercase().contains("grav"), "{k:?}: {}", k.pt());
        }
        assert_eq!(Lang::Pt.fill(S::Applying, &["2", "5"]), "Salvando no mouse: 2 de 5");
    }

    /// One pending change is singular in the sheet that asks before a profile switch.
    #[test]
    fn one_pending_change_is_singular() {
        assert_eq!(
            Lang::Pt.fill(S::SwitchPendingBodyOne, &["1", "2"]),
            "A alteração pendente do perfil\u{a0}1 não passa para o perfil\u{a0}2."
        );
        assert_eq!(Lang::En.fill(S::SwitchPendingBodyOne, &["1", "2"]), "The unsaved change on profile\u{a0}1 doesn't carry over to profile\u{a0}2.");
    }
}
