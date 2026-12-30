// Local chat view. All generated content is rendered as text, including streamed deltas.
function playgroundRuntime(model) {
  const runtime = benchmarkRuntimes[model?.format];
  if (model?.format === "gguf") {
    return { ...runtime, pathKey: "llama_server", executable: "llama-server" };
  }
  return runtime;
}

function playgroundModel() {
  const models = benchmarkModels();
  return (
    models.find(
      (model) => benchmarkModelKey(model) === state.playground.modelKey,
    ) || models[0]
  );
}

function playgroundThread(model) {
  if (!model) return [];
  const key = benchmarkModelKey(model);
  if (!state.playground.conversations.has(key)) {
    state.playground.conversations.set(key, []);
  }
  return state.playground.conversations.get(key);
}

function playgroundExecutable(runtime) {
  if (!runtime) return "";
  return (
    localStorage.getItem(`uma.playground.${runtime.pathKey}`) ||
    (runtime.pathKey === "python"
      ? localStorage.getItem("uma.benchmark.python")
      : null) ||
    state.playground.paths?.[runtime.pathKey] ||
    ""
  );
}

function playgroundMessage(message, index) {
  const assistant = message.role === "assistant";
  const waiting =
    assistant &&
    !message.content &&
    !message.reasoning &&
    message.status === "streaming";
  return `<article class="chat-message ${assistant ? "chat-assistant" : "chat-user"}" data-chat-index="${index}">
      <div class="chat-role">${assistant ? "Model" : "You"} ${message.status === "stopped" ? badge("Stopped", "warn") : message.status === "error" ? badge("Interrupted", "warn") : ""}</div>
      ${assistant ? `<details class="chat-reasoning" ${message.reasoning ? "" : "hidden"}><summary>Reasoning</summary><div class="chat-reasoning-text">${esc(message.reasoning || "")}</div></details>` : ""}
      <div class="chat-text">${waiting ? "Waiting for response…" : esc(message.content || "")}</div>
      </article>`;
}

function playground() {
  const chat = state.playground;
  const models = benchmarkModels();
  const model = playgroundModel();
  const runtime = playgroundRuntime(model);
  const messages = playgroundThread(model);
  const executable = playgroundExecutable(runtime);
  return `<div class="playground-layout">
    <article class="panel playground-controls">
      <h2>Model settings</h2>
      ${
        models.length
          ? `<div class="fields">
        <label>Local model<select id="playground-model" ${chat.running ? "disabled" : ""}>${models.map((entry, index) => `<option value="${index}" ${entry === model ? "selected" : ""}>${esc(entry.name)} · ${esc(format(entry.format))}</option>`).join("")}</select></label>
        <p class="path">${esc(model.root)}</p>
        <label>Runtime<input readonly value="${esc(runtime?.name || "Unavailable")}"></label>
        ${runtime ? `<label>${esc(runtime.executable)} executable<input id="playground-executable" value="${esc(executable)}" placeholder="Select a local executable" ${chat.running ? "disabled" : ""}></label><div class="actions"><button id="choose-playground-runtime" class="secondary" ${chat.running ? "disabled" : ""}>Choose executable</button></div>` : ""}
        <label>Compute device<select id="playground-mode" ${chat.running ? "disabled" : ""}><option value="gpu" ${chat.mode === "gpu" ? "selected" : ""}>GPU / acceleration</option><option value="cpu" ${chat.mode === "cpu" ? "selected" : ""}>CPU</option></select></label>
        <label>Maximum response tokens<select id="playground-tokens" ${chat.running ? "disabled" : ""}>${[64, 128, 256, 512, 1024].map((tokens) => `<option ${tokens === chat.tokens ? "selected" : ""}>${tokens}</option>`).join("")}</select></label>
        </div><p class="playground-hint">Each reply uses the selected local runtime and the previous chat turns.</p>`
          : empty(
              "No local models",
              "Download, migrate, or scan a model first.",
              button("playground-models", "View models"),
            )
      }
    </article>
    <article class="panel playground-chat">
      <div class="panel-header"><div class="grow"><h2>${model ? esc(model.name) : "Chat"}</h2><p id="playground-status" role="status">${esc(chat.running ? chat.phase || "Loading model" : chat.phase || "Ready")}</p></div><button class="secondary" id="playground-new" ${chat.running || !messages.length ? "disabled" : ""}>New chat</button></div>
      <div id="playground-log" class="playground-log" aria-label="Conversation">
        ${messages.length ? messages.map(playgroundMessage).join("") : `<div class="playground-start"><h3>Start a conversation</h3><p>Write a question, test a prompt, or ask for a follow-up response.</p></div>`}
      </div>
      ${chat.error ? `<div class="warning playground-error" role="alert">${esc(chat.error)}</div>` : ""}
      <form id="playground-form" class="playground-composer">
        <label class="sr-only" for="playground-prompt">Message</label><textarea id="playground-prompt" rows="3" placeholder="Type a message…" ${model ? "" : "disabled"}>${esc(chat.draft)}</textarea>
        <div class="actions"><small>Ctrl or ⌘ + Enter to send</small><div class="grow"></div>${chat.running ? `<button type="button" id="playground-stop" class="danger" ${chat.stopping ? "disabled" : ""}>Stop response</button>` : `<button type="submit" id="playground-send" class="primary" ${!model || !runtime || !chat.draft.trim() ? "disabled" : ""}>Send prompt</button>`}</div>
      </form>
    </article>
  </div>`;
}

function scrollPlayground(force = false) {
  const log = $("#playground-log");
  if (
    log &&
    (force || log.scrollHeight - log.scrollTop - log.clientHeight < 100)
  ) {
    log.scrollTop = log.scrollHeight;
  }
}

function updatePlaygroundMessage(index, message) {
  const log = $("#playground-log");
  const row = log?.querySelector(`[data-chat-index="${index}"]`);
  if (!row) return;
  const atBottom = log.scrollHeight - log.scrollTop - log.clientHeight < 100;
  row.querySelector(".chat-text").textContent = message.content;
  if (message.reasoning) {
    row.querySelector(".chat-reasoning").hidden = false;
    row.querySelector(".chat-reasoning-text").textContent = message.reasoning;
  }
  if (atBottom) scrollPlayground(true);
}

async function refreshPlayground() {
  try {
    state.playground.paths = await invoke("playground_runtime_paths", {
      completion:
        localStorage.getItem("uma.benchmark.llama_cpp") ||
        state.benchmark.paths?.llama_cpp ||
        null,
    });
  } catch (error) {
    state.playground.error = String(error);
  }
  if (state.page === "playground" && !state.playground.running) {
    render();
    scrollPlayground(true);
  }
}

function conversationContext(messages, prompt) {
  const result = [];
  for (let index = 0; index + 1 < messages.length; index += 2) {
    const user = messages[index];
    const assistant = messages[index + 1];
    if (
      user.role === "user" &&
      assistant.role === "assistant" &&
      assistant.content.trim()
    ) {
      result.push(
        { role: "user", content: user.content },
        { role: "assistant", content: assistant.content },
      );
    }
  }
  result.push({ role: "user", content: prompt });
  return result;
}

async function sendPlayground() {
  const chat = state.playground;
  if (chat.running) return;
  const model = playgroundModel();
  const runtime = playgroundRuntime(model);
  if (!runtime || !model) return;
  const prompt = $("#playground-prompt").value.trim();
  const executable = $("#playground-executable").value.trim();
  if (!prompt) return;
  if (!executable) {
    chat.error = "Select the installed runtime executable first.";
    render();
    return;
  }
  if (!window.__TAURI__?.core.Channel) {
    chat.error = "Open the packaged desktop app to stream local responses.";
    render();
    return;
  }
  chat.modelKey = benchmarkModelKey(model);
  localStorage.setItem(`uma.playground.${runtime.pathKey}`, executable);
  const thread = playgroundThread(model);
  const messages = conversationContext(thread, prompt);
  const response = {
    role: "assistant",
    content: "",
    reasoning: "",
    status: "streaming",
  };
  thread.push({ role: "user", content: prompt }, response);
  const index = thread.length - 1;
  const active = {};
  chat.active = active;
  chat.draft = "";
  chat.running = true;
  chat.stopping = false;
  chat.phase = "Loading model";
  chat.error = "";
  render();
  scrollPlayground(true);
  const channel = new window.__TAURI__.core.Channel();
  channel.onmessage = (event) => {
    if (chat.active !== active) return;
    if (event.type === "phase") {
      chat.phase = event.message;
      const status = $("#playground-status");
      if (status)
        status.textContent = chat.stopping ? "Stopping response…" : chat.phase;
    } else if (event.type === "delta" || event.type === "reasoning") {
      if (event.type === "delta") response.content += event.text;
      else response.reasoning += event.text;
      if (state.page === "playground") updatePlaygroundMessage(index, response);
    }
  };
  try {
    const result = await invoke("playground_generate", {
      library: state.library || null,
      request: {
        model,
        executable,
        runtime: runtime.id,
        mode: chat.mode,
        max_tokens: chat.tokens,
        messages,
      },
      onEvent: channel,
    });
    response.content = result.text;
    response.reasoning = result.reasoning;
    response.status = result.stopped ? "stopped" : "complete";
    chat.phase = result.stopped ? "Response stopped" : "Ready";
    if (!result.stopped && !result.text.trim()) {
      chat.error =
        "The model returned no final text. Try a longer response limit or another prompt.";
    }
  } catch (error) {
    chat.error = String(error);
    chat.phase = "Response interrupted";
    response.status = "error";
  } finally {
    chat.active = null;
    chat.running = false;
    chat.stopping = false;
    if (state.page === "playground") {
      render();
      scrollPlayground(true);
      $("#playground-prompt")?.focus();
    }
  }
}

async function stopPlayground() {
  const chat = state.playground;
  if (!chat.running || chat.stopping) return;
  chat.stopping = true;
  const status = $("#playground-status");
  if (status) status.textContent = "Stopping response…";
  const button = $("#playground-stop");
  if (button) button.disabled = true;
  try {
    const accepted = await invoke("playground_stop");
    if (!accepted && chat.running) {
      chat.stopping = false;
      if (button) button.disabled = false;
      if (status) status.textContent = chat.phase;
    }
  } catch (error) {
    chat.error = String(error);
    chat.stopping = false;
    if (state.page === "playground") render();
  }
}

function wirePlayground() {
  const chat = state.playground;
  $("#playground-models")?.addEventListener("click", () => navigate("library"));
  $("#playground-model")?.addEventListener("change", (event) => {
    chat.modelKey = benchmarkModelKey(
      benchmarkModels()[Number(event.target.value)],
    );
    chat.error = "";
    chat.phase = "Ready";
    chat.draft = "";
    render();
    scrollPlayground(true);
  });
  $("#playground-mode")?.addEventListener("change", (event) => {
    chat.mode = event.target.value;
  });
  $("#playground-tokens")?.addEventListener("change", (event) => {
    chat.tokens = Number(event.target.value);
  });
  $("#playground-executable")?.addEventListener("change", (event) => {
    const runtime = playgroundRuntime(playgroundModel());
    if (runtime)
      localStorage.setItem(
        `uma.playground.${runtime.pathKey}`,
        event.target.value.trim(),
      );
  });
  $("#choose-playground-runtime")?.addEventListener("click", async () => {
    try {
      const runtime = playgroundRuntime(playgroundModel());
      const path = await invoke("plugin:dialog|open", {
        options: { multiple: false, title: `Choose ${runtime.executable}` },
      });
      if (path) {
        localStorage.setItem(`uma.playground.${runtime.pathKey}`, path);
        const input = $("#playground-executable");
        if (input) input.value = path;
      }
    } catch (error) {
      chat.error = String(error);
      render();
    }
  });
  $("#playground-new")?.addEventListener("click", () => {
    const model = playgroundModel();
    if (!model || chat.running) return;
    chat.conversations.set(benchmarkModelKey(model), []);
    chat.draft = "";
    chat.error = "";
    chat.phase = "Ready";
    render();
    $("#playground-prompt")?.focus();
  });
  $("#playground-prompt")?.addEventListener("input", (event) => {
    chat.draft = event.target.value;
    const send = $("#playground-send");
    if (send) send.disabled = !chat.draft.trim();
  });
  $("#playground-prompt")?.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      if (!chat.running) void sendPlayground();
    }
  });
  $("#playground-form")?.addEventListener("submit", (event) => {
    event.preventDefault();
    void sendPlayground();
  });
  $("#playground-stop")?.addEventListener("click", () => void stopPlayground());
  if (state.page === "playground") scrollPlayground(true);
}
