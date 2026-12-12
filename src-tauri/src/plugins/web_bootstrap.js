(() => {
  const session = Object.freeze(__ZERO_SESSION_BINDING__);
  const invoke = window.__TAURI_INTERNALS__.invoke;
  if (session.background) {
    for (const [name, value] of Object.entries({alert: () => undefined, confirm: () => false, prompt: () => null, print: () => undefined, open: () => null, focus: () => undefined})) {
      Object.defineProperty(window, name, {value, writable: false, configurable: false});
    }
  }
  Object.defineProperty(window, '__ZERO_PLUGIN_TRANSPORT__', {
    value: Object.freeze({
      session,
      ...(window.__ZERO_UPDATE_PROBE__ ? {
        activated: () => invoke('plugin_activation_complete', {input: {sessionId: session.sessionId, generation: session.generation}}),
      } : {}),
      ready: () => invoke('plugin_session_ready', {input: {sessionId: session.sessionId, generation: session.generation}}),
      request: request => invoke('plugin_invoke', {input: {request}}),
      cancel: request => invoke('plugin_cancel', {input: {request}}),
      upload: (request, bytes) => invoke('plugin_upload', bytes, {headers: {'x-zero-plugin-request': JSON.stringify(request)}}),
    }), writable: false, configurable: false,
  });
})();
