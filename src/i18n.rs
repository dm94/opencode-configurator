/// UI language. Default comes from the operating system.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

impl Lang {
    pub fn all() -> [Lang; 2] {
        [Lang::En, Lang::Es]
    }

    /// Language from the system: environment variables first, then the Windows UI language.
    pub fn from_system() -> Lang {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(v) = std::env::var(var) {
                let v = v.trim().to_lowercase();
                if v.is_empty() {
                    continue;
                }
                if v.starts_with("es") {
                    return Lang::Es;
                }
                if v.starts_with("en") {
                    return Lang::En;
                }
            }
        }
        #[cfg(windows)]
        {
            // LANGID: low 10 bits are the primary language ID (0x0a = Spanish, 0x09 = English).
            let primary = (unsafe { GetUserDefaultUILanguage() } & 0x3ff) as u32;
            if primary == 0x0a {
                return Lang::Es;
            }
            if primary == 0x09 {
                return Lang::En;
            }
        }
        Lang::En
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
        }
    }
}

/// Translate a key. Unknown keys return the key itself.
pub fn t<'a>(lang: Lang, key: &'a str) -> &'a str {
    let pair: (&'static str, &'static str) = match key {
        // Top bar
        "app.title" => ("OpenCode Configurator", "OpenCode Configurator"),
        "top.project" => ("Project", "Proyecto"),
        "top.project_hover" => ("Edit ./opencode.jsonc", "Editar ./opencode.jsonc"),
        "top.global" => ("Global", "Global"),
        "top.global_hover" => (
            "Edit ~/.config/opencode/opencode.jsonc",
            "Editar ~/.config/opencode/opencode.jsonc",
        ),
        "top.file" => ("File:", "Archivo:"),
        "top.load" => ("Load", "Cargar"),
        "top.save" => ("💾 Save", "💾 Guardar"),
        "top.language" => ("Language", "Idioma"),
        // Tabs
        "tab.agents" => ("Agents", "Agentes"),
        "tab.mcps" => ("MCPs", "MCPs"),
        "tab.skills" => ("Skills", "Skills"),
        "tab.subagents" => ("Subagents", "Subagentes"),
        // Status
        "status.no_file" => (
            "opencode.jsonc does not exist: it will be created when you save.",
            "No existe opencode.jsonc: se creará al guardar.",
        ),
        "status.loaded" => ("Config loaded: {0}", "Config cargada: {0}"),
        "status.need_path" => ("Enter a file path.", "Escribe una ruta de archivo."),
        "status.saved" => ("Saved to {0}", "Guardado en {0}"),
        // Shared options
        "common.add" => ("Add", "Añadir"),
        "opt.inherit" => ("Inherit", "Heredar"),
        "opt.allow" => ("Allow", "Permitir"),
        "opt.ask" => ("Ask", "Preguntar"),
        "opt.deny" => ("Deny", "Denegar"),
        "opt.default" => ("Default", "Por defecto"),
        "opt.yes" => ("Yes", "Sí"),
        "opt.no" => ("No", "No"),
        // Agents tab
        "agents.title" => ("Agents", "Agentes"),
        "agents.select_hint" => ("Select one to edit it.", "Selecciona uno para editarlo."),
        "agents.empty" => ("No agents yet.", "Aún no hay agentes."),
        "agents.group_config" => ("In the configuration JSON", "En el JSON de configuración"),
        "agents.group_files" => (
            "Markdown files (agent/ and agents/)",
            "Archivos Markdown (agent/ y agents/)",
        ),
        "agents.new" => ("New agent", "Nuevo agente"),
        "agents.new_hint" => ("e.g. reviewer", "ej: reviewer"),
        "agents.add" => ("Add", "Añadir"),
        "agents.err_id" => ("Type an agent ID.", "Escribe un ID para el agente."),
        "agents.err_space" => ("The ID cannot contain spaces.", "El ID no puede tener espacios."),
        "agents.err_exists" => ("Agent '{0}' already exists.", "El agente '{0}' ya existe."),
        "agents.added" => ("Agent '{0}' added.", "Agente '{0}' añadido."),
        "agents.builtin" => ("Add built-in agent:", "Añadir agente integrado:"),
        "agents.builtin_added" => (
            "Built-in agent '{0}' added to override.",
            "Agente integrado '{0}' añadido para sobrescribir.",
        ),
        "agents.none_selected" => (
            "Select an agent or add a new one.",
            "Selecciona un agente o añade uno nuevo.",
        ),
        "agents.delete" => ("Delete agent", "Eliminar agente"),
        "agents.info_config" => (
            "Stored in agents.{0} of opencode.json. Changes are written when you choose Save.",
            "Se guarda en agents.{0} de opencode.json. Los cambios se escriben al elegir Guardar.",
        ),
        "agents.info_file" => (
            "Markdown file ({0}): {1}  ·  File ID: {2}. Changes are saved to the file immediately. The system prompt is saved as the file body.",
            "Archivo Markdown ({0}): {1}  ·  ID de archivo: {2}. Los cambios se guardan en el archivo al instante. El prompt de sistema se guarda como cuerpo del archivo.",
        ),
        "agents.field.description" => ("Description", "Descripción"),
        "agents.description_hint" => (
            "What it is for (key for subagents)",
            "Para qué sirve (clave en subagentes)",
        ),
        "agents.field.mode" => ("Mode", "Modo"),
        "agents.field.model" => ("Model", "Modelo"),
        "agents.model_hint" => (
            "provider/model#variant (empty = inherit)",
            "provider/model#variant (vacío = heredar)",
        ),
        "agents.field.color" => ("Color", "Color"),
        "agents.field.steps" => ("Max steps", "Pasos máximos"),
        "agents.field.hidden" => ("Hidden", "Oculto"),
        "agents.hidden_hint" => (
            "Do not show in lists or the subagent catalog",
            "No mostrar en listados ni catálogo de subagentes",
        ),
        "agents.field.disabled" => ("Disabled", "Desactivado"),
        "agents.disabled_hint" => ("Disable this agent", "Desactivar este agente"),
        "agents.system" => ("System prompt", "Prompt de sistema"),
        "agents.system_file" => (
            "System prompt (Markdown file body)",
            "Prompt de sistema (cuerpo del archivo Markdown)",
        ),
        "agents.system_hint" => (
            "Agent-specific instructions...",
            "Instrucciones propias del agente...",
        ),
        "agents.mcps" => ("MCPs it can use", "MCPs que puede usar"),
        "agents.mcps_empty" => (
            "No MCP servers. Add them in the MCPs tab.",
            "No hay servidores MCP. Añádelos en la pestaña MCPs.",
        ),
        "agents.mcp_hover" => (
            "Unchecking adds a deny rule for this server's tools.",
            "Desmarcar añade una regla deny para las herramientas de este servidor.",
        ),
        "agents.skills" => ("Allowed skills", "Skills permitidas"),
        "agents.skills_empty" => (
            "No skills found. Create one or add sources in the Skills tab.",
            "No se encontraron skills. Crea una o añade fuentes en la pestaña Skills.",
        ),
        "agents.skills_hint" => (
            "Inherit adds no rule. Deny hides the skill from this agent.",
            "Heredar no añade regla. Denegar oculta la skill a este agente.",
        ),
        "agents.rules" => ("All agent permission rules", "Todas las reglas de permisos del agente"),
        "agents.rules_empty" => ("No own rules.", "Sin reglas propias."),
        "agents.rules_action" => ("Action", "Acción"),
        "agents.rules_resource" => ("Resource", "Recurso"),
        "agents.rules_effect" => ("Effect", "Efecto"),
        "agents.rules_remove" => ("Remove", "Quitar"),
        "agents.rule_action_hint" => ("action (shell, edit, subagent...)", "acción (shell, edit, subagent...)"),
        "agents.rule_resource_hint" => (
            "resource (*, git status *, reviewer)",
            "recurso (*, git status *, reviewer)",
        ),
        "agents.add_rule" => ("Add rule", "Añadir regla"),
        "agents.rule_err" => (
            "The rule needs an action and a resource.",
            "La regla necesita acción y recurso.",
        ),
        "agents.rules_hint" => (
            "The last matching rule wins; new rules are added at the end.",
            "La última regla que coincide gana; las reglas nuevas se añaden al final.",
        ),
        "agents.subagents_hint" => (
            "The subagents this agent can launch are configured in the Subagents tab.",
            "Los subagentes que puede lanzar este agente se configuran en la pestaña Subagentes.",
        ),
        "agents.deleted_config" => (
            "Agent '{0}' deleted from the JSON. Save to apply.",
            "Agente '{0}' eliminado del JSON. Guarda para aplicar.",
        ),
        "agents.file_deleted" => ("File deleted: {0}", "Archivo eliminado: {0}"),
        // MCP tab
        "mcp.title" => ("MCP servers", "Servidores MCP"),
        "mcp.store_hint" => (
            "Stored in mcp.servers.<name>.",
            "Se guardan en mcp.servers.<nombre>.",
        ),
        "mcp.empty" => ("No servers yet.", "Aún no hay servidores."),
        "mcp.disabled_tag" => (" · disabled", " · desactivado"),
        "mcp.new" => ("New server", "Nuevo servidor"),
        "mcp.new_hint" => ("e.g. context7", "ej: context7"),
        "mcp.err_name" => ("Type a server name.", "Escribe un nombre para el servidor."),
        "mcp.err_space" => ("The name cannot contain spaces.", "El nombre no puede tener espacios."),
        "mcp.err_exists" => ("Server '{0}' already exists.", "El servidor '{0}' ya existe."),
        "mcp.added" => ("Server '{0}' added (local).", "Servidor '{0}' añadido (local)."),
        "mcp.none_selected" => (
            "Select an MCP server or add a new one.",
            "Selecciona un servidor MCP o añade uno nuevo.",
        ),
        "mcp.delete" => ("Delete server", "Eliminar servidor"),
        "mcp.field.type" => ("Type", "Tipo"),
        "mcp.field.url" => ("URL", "URL"),
        "mcp.field.headers" => ("Headers", "Cabeceras"),
        "mcp.field.oauth" => ("OAuth", "OAuth"),
        "mcp.oauth_hint" => (
            "Use OAuth (unchecking writes oauth: false)",
            "Usar OAuth (desmarcar escribe oauth: false)",
        ),
        "mcp.field.command" => ("Command", "Comando"),
        "mcp.field.cwd" => ("Directory (cwd)", "Directorio (cwd)"),
        "mcp.field.env" => ("Environment", "Entorno"),
        "mcp.field.disabled" => ("Disabled", "Desactivado"),
        "mcp.disabled_hint" => (
            "Do not connect (disabled: true)",
            "No conectar (disabled: true)",
        ),
        "mcp.field.codemode" => ("Code Mode", "Code Mode"),
        "mcp.field.pool" => ("Pool", "Pool"),
        "mcp.field.protocol" => ("Protocol", "Protocolo"),
        "mcp.usage" => ("Use per agent", "Uso por agente"),
        "mcp.usage_hint" => (
            "Check or uncheck each server in the Agents tab to limit which agent can use each MCP.",
            "Marca o desmarca cada servidor en la pestaña Agentes para limitar qué agente puede usar cada MCP.",
        ),
        "mcp.secret_hint" => (
            "Use {env:VARIABLE} for secrets; do not write keys in the file.",
            "Usa {env:VARIABLE} para secretos; no escribas claves en el archivo.",
        ),
        "mcp.deleted" => ("Server '{0}' deleted.", "Servidor '{0}' eliminado."),
        // Skills tab
        "skills.title" => ("Found skills", "Skills encontradas"),
        "skills.search_hint" => (
            "Searches ~/.config/opencode/skills, .opencode/skills and the config sources.",
            "Busca en ~/.config/opencode/skills, .opencode/skills y las fuentes de config.",
        ),
        "skills.empty" => ("No skills found.", "No se encontraron skills."),
        "skills.sources" => ("Sources in skills[]", "Fuentes en skills[]"),
        "skills.remove" => ("Remove", "Quitar"),
        "skills.source_hint" => ("./team-skills or https://...", "./team-skills o https://..."),
        "skills.add" => ("Add", "Añadir"),
        "skills.src_err" => ("Type a path or URL.", "Escribe una ruta o URL."),
        "skills.src_exists" => ("That source already exists.", "Esa fuente ya existe."),
        "skills.create" => ("Create new skill", "Crear skill nueva"),
        "skills.create_hint" => ("e.g. git-release", "ej: git-release"),
        "skills.create_btn" => ("Create", "Crear"),
        "skills.created" => ("Skill created: {0}", "Skill creada: {0}"),
        "skills.create_path" => (
            "Created at .opencode/skills/<id>/SKILL.md",
            "Se crea en .opencode/skills/<id>/SKILL.md",
        ),
        "skills.none_selected" => (
            "Select a skill to edit it or create a new one.",
            "Selecciona una skill para editarla o crea una nueva.",
        ),
        "skills.field.name" => ("Name", "Nombre"),
        "skills.field.description" => ("Description", "Descripción"),
        "skills.desc_hint" => ("When to use it; the model sees it", "Cuándo usarla; la ve el modelo"),
        "skills.autoinvoke" => (
            "Auto-invoke: show the skill to the model in its available list",
            "Autoinvocar: mostrar la skill al modelo en su lista disponible",
        ),
        "skills.body" => ("Instructions (SKILL.md body)", "Instrucciones (cuerpo de SKILL.md)"),
        "skills.save" => ("💾 Save skill", "💾 Guardar skill"),
        "skills.saved" => ("Skill saved: {0}", "Skill guardada: {0}"),
        "skills.save_err" => ("Could not save: {0}", "No se pudo guardar: {0}"),
        "skills.perm_hint" => (
            "Each skill's permission per agent is set in the Agents tab.",
            "El permiso de cada skill por agente se ajusta en la pestaña Agentes.",
        ),
        // Subagents tab
        "sub.title" => ("Subagents each agent can launch", "Subagentes que puede lanzar cada agente"),
        "sub.hint" => (
            "Includes agents from the JSON and Markdown files. Each cell adds a 'subagent' rule with the subagent ID. 'Base' applies to all (resource *). The last matching rule wins. With own permissions, the child uses its rules, not the parent's. Changes in Markdown files are saved immediately.",
            "Incluye agentes del JSON y archivos Markdown. Cada celda añade una regla 'subagent' con el ID del subagente. 'Base' aplica a todos (recurso *). La última regla que coincide gana. Con permisos propios, el hijo usa sus reglas, no las del padre. Los cambios en archivos Markdown se guardan al instante.",
        ),
        "sub.empty" => (
            "No agents. Create one in the Agents tab or check your configuration.",
            "No hay agentes. Crea uno en la pestaña Agentes o revisa tu configuración.",
        ),
        "sub.no_targets" => (
            "No agents with mode 'subagent' or 'all'. Change an agent's mode to control it here.",
            "No hay agentes con modo 'subagent' o 'all'. Cambia el modo de un agente para poder controlarlo aquí.",
        ),
        "sub.parent_col" => ("Parent agent", "Agente padre"),
        "sub.base_col" => ("Base (all)", "Base (todos)"),
        "sub.tip" => (
            "Tip: to deny all and allow only 'reviewer', set 'Base' to Deny and 'reviewer' to Allow. Built-in 'general' and 'explore' exist even if not in the table; use the parent agent's rules field to control them.",
            "Consejo: para denegar todos y permitir solo 'reviewer', pon 'Base' en Denegar y 'reviewer' en Permitir. Los integrados 'general' y 'explore' existen aunque no estén en la tabla; usa el campo de reglas del agente padre para controlarlos.",
        ),
        // Errors from the backend
        "err.read" => ("Could not read {0}: {1}", "No se pudo leer {0}: {1}"),
        "err.write" => ("Could not write {0}: {1}", "No se pudo escribir {0}: {1}"),
        "err.create_dir" => ("Could not create {0}: {1}", "No se pudo crear {0}: {1}"),
        "err.json" => ("Invalid JSON in {0}: {1}", "JSON inválido en {0}: {1}"),
        "err.serialize" => ("Could not serialize: {0}", "No se pudo serializar: {0}"),
        "err.skill_id" => (
            "The ID must be lowercase letters, digits and hyphens (e.g. git-release).",
            "El ID debe ser minúsculas, números y guiones (ej: git-release).",
        ),
        "err.skill_exists" => ("Skill '{0}' already exists at {1}", "La skill '{0}' ya existe en {1}"),
        _ => return key,
    };
    match lang {
        Lang::En => pair.0,
        Lang::Es => pair.1,
    }
}

/// Translate and fill `{0}`, `{1}`, ... placeholders.
pub fn f(lang: Lang, key: &str, args: &[&str]) -> String {
    let mut out = t(lang, key).to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_placeholders() {
        assert_eq!(f(Lang::En, "status.saved", &["x.json"]), "Saved to x.json");
        assert_eq!(f(Lang::Es, "status.saved", &["x.json"]), "Guardado en x.json");
        assert_eq!(t(Lang::Es, "tab.agents"), "Agentes");
        assert_eq!(t(Lang::En, "unknown.key"), "unknown.key");
    }
}
