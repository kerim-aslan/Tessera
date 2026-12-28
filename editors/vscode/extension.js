// Zero-dependency VS Code & Antigravity LSP client for Tessera UI (.tess)
'use strict';

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const path = require('path');
const os = require('os');

class TesseraLspClient {
  constructor(context, output) {
    this.context = context;
    this.output = output;
    this.proc = null;
    this.buffer = Buffer.alloc(0);
    this.nextId = 1;
    this.pending = new Map();
    this.diagnostics = vscode.languages.createDiagnosticCollection('tessera');
    this.ready = false;
  }

  resolveServerBinary() {
    const cfgPath = vscode.workspace.getConfiguration('tessera').get('lsp.path', '').trim();
    const exeName = process.platform === 'win32' ? 'tessera-lsp.exe' : 'tessera-lsp';
    const candidates = [];
    if (cfgPath) candidates.push(cfgPath);
    // Bundled binary right inside the extension folder (works out of the box everywhere)
    candidates.push(path.join(this.context.extensionPath, 'bin', exeName));
    // Workspace build folders
    for (const folder of vscode.workspace.workspaceFolders || []) {
      const root = folder.uri.fsPath;
      candidates.push(path.join(root, 'target', 'release', exeName));
      candidates.push(path.join(root, 'target', 'debug', exeName));
    }
    // Cargo global bin
    candidates.push(path.join(os.homedir(), '.cargo', 'bin', exeName));

    for (const c of candidates) {
      if (c && fs.existsSync(c)) {
        return c;
      }
    }
    return exeName; // fallback to PATH
  }

  start() {
    const bin = this.resolveServerBinary();
    this.output.appendLine(`[tessera-lsp] starting: ${bin}`);
    try {
      this.proc = cp.spawn(bin, [], { stdio: ['pipe', 'pipe', 'pipe'] });
    } catch (err) {
      this.output.appendLine(`[tessera-lsp] failed to spawn: ${err.message}`);
      return;
    }

    this.proc.stdout.on('data', (chunk) => this.onStdout(chunk));
    this.proc.stderr.on('data', (chunk) => this.output.appendLine(chunk.toString('utf8')));
    this.proc.on('error', (err) => {
      this.output.appendLine(`[tessera-lsp] process error: ${err.message}`);
    });
    this.proc.on('exit', (code) => {
      this.output.appendLine(`[tessera-lsp] exited with code ${code}`);
      this.ready = false;
      for (const [, reject] of this.pending.values()) {
        reject(new Error('LSP exited'));
      }
      this.pending.clear();
    });

    this.request('initialize', {
      processId: process.pid,
      rootUri: vscode.workspace.workspaceFolders?.[0]?.uri.toString() || null,
      capabilities: {},
    }).then(() => {
      this.notify('initialized', {});
      this.ready = true;
      for (const doc of vscode.workspace.textDocuments) {
        if (doc.languageId === 'tess') {
          this.didOpen(doc);
        }
      }
    }).catch((err) => {
      this.output.appendLine(`[tessera-lsp] initialize error: ${err.message}`);
    });
  }

  stop() {
    this.diagnostics.dispose();
    if (this.proc) {
      try {
        this.notify('shutdown', {});
        this.notify('exit', {});
      } catch (_) {}
      try {
        this.proc.kill();
      } catch (_) {}
      this.proc = null;
    }
  }

  sendRaw(obj) {
    if (!this.proc || !this.proc.stdin.writable) return;
    const json = JSON.stringify(obj);
    const len = Buffer.byteLength(json, 'utf8');
    const frame = `Content-Length: ${len}\r\n\r\n${json}`;
    this.proc.stdin.write(frame, 'utf8');
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, [resolve, reject]);
      this.sendRaw({ jsonrpc: '2.0', id, method, params });
    });
  }

  notify(method, params) {
    this.sendRaw({ jsonrpc: '2.0', method, params });
  }

  onStdout(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      const headerEnd = this.buffer.indexOf('\r\n\r\n');
      if (headerEnd === -1) break;
      const headerStr = this.buffer.slice(0, headerEnd).toString('ascii');
      const match = /Content-Length:\s*(\d+)/i.exec(headerStr);
      if (!match) {
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const len = parseInt(match[1], 10);
      const total = headerEnd + 4 + len;
      if (this.buffer.length < total) break;
      const bodyStr = this.buffer.slice(headerEnd + 4, total).toString('utf8');
      this.buffer = this.buffer.slice(total);
      try {
        const msg = JSON.parse(bodyStr);
        this.handleMessage(msg);
      } catch (e) {
        this.output.appendLine(`[tessera-lsp] JSON parse error: ${e.message}`);
      }
    }
  }

  handleMessage(msg) {
    if (msg.id !== undefined && this.pending.has(msg.id)) {
      const [resolve, reject] = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message || 'LSP error'));
      else resolve(msg.result);
      return;
    }
    if (msg.method === 'textDocument/publishDiagnostics' && msg.params) {
      const uri = vscode.Uri.parse(msg.params.uri);
      const diags = (msg.params.diagnostics || []).map((d) => {
        const range = toVsRange(d.range);
        const sev = d.severity === 2
          ? vscode.DiagnosticSeverity.Warning
          : vscode.DiagnosticSeverity.Error;
        const diag = new vscode.Diagnostic(range, d.message, sev);
        diag.source = d.source || 'tessera-lsp';
        return diag;
      });
      this.diagnostics.set(uri, diags);
    }
  }

  didOpen(doc) {
    this.notify('textDocument/didOpen', {
      textDocument: {
        uri: doc.uri.toString(),
        languageId: doc.languageId,
        version: doc.version,
        text: doc.getText(),
      },
    });
  }

  didChange(doc) {
    this.notify('textDocument/didChange', {
      textDocument: { uri: doc.uri.toString(), version: doc.version },
      contentChanges: [{ text: doc.getText() }],
    });
  }

  didSave(doc) {
    this.notify('textDocument/didSave', {
      textDocument: { uri: doc.uri.toString() },
      text: doc.getText(),
    });
  }

  didClose(doc) {
    this.notify('textDocument/didClose', {
      textDocument: { uri: doc.uri.toString() },
    });
  }
}

function toVsRange(r) {
  return new vscode.Range(
    new vscode.Position(r.start.line, r.start.character),
    new vscode.Position(r.end.line, r.end.character)
  );
}

function toVsCompletionKind(lspKind) {
  switch (lspKind) {
    case 7: return vscode.CompletionItemKind.Class;
    case 10: return vscode.CompletionItemKind.Property;
    case 12: return vscode.CompletionItemKind.Value;
    case 16: return vscode.CompletionItemKind.Color;
    case 20: return vscode.CompletionItemKind.EnumMember;
    default: return vscode.CompletionItemKind.Text;
  }
}

function toVsSymbol(sym) {
  const kind = sym.kind === 5
    ? vscode.SymbolKind.Class
    : sym.kind === 13
      ? vscode.SymbolKind.Variable
      : vscode.SymbolKind.Module;
  const ds = new vscode.DocumentSymbol(
    sym.name,
    '',
    kind,
    toVsRange(sym.range),
    toVsRange(sym.selectionRange)
  );
  if (Array.isArray(sym.children)) {
    ds.children = sym.children.map(toVsSymbol);
  }
  return ds;
}

let client = null;

function activate(context) {
  const output = vscode.window.createOutputChannel('Tessera LSP');
  client = new TesseraLspClient(context, output);
  client.start();

  const selector = { language: 'tess', scheme: 'file' };

  context.subscriptions.push(
    output,
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.languageId === 'tess') client.didOpen(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((e) => {
      if (e.document.languageId === 'tess') client.didChange(e.document);
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (doc.languageId === 'tess') client.didSave(doc);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (doc.languageId === 'tess') client.didClose(doc);
    }),
    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        async provideCompletionItems(doc, pos) {
          if (!client.ready) return [];
          const res = await client.request('textDocument/completion', {
            textDocument: { uri: doc.uri.toString() },
            position: { line: pos.line, character: pos.character },
          });
          const items = (res && res.items) ? res.items : [];
          return items.map((it) => {
            const ci = new vscode.CompletionItem(it.label, toVsCompletionKind(it.kind));
            if (it.detail) ci.detail = it.detail;
            if (it.documentation) ci.documentation = new vscode.MarkdownString(it.documentation);
            if (it.insertText) {
              ci.insertText = it.insertTextFormat === 2
                ? new vscode.SnippetString(it.insertText)
                : it.insertText;
            }
            return ci;
          });
        },
      },
      '.', ':', '"'
    ),
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, pos) {
        if (!client.ready) return null;
        const res = await client.request('textDocument/hover', {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
        });
        if (!res || !res.contents) return null;
        const val = typeof res.contents === 'string' ? res.contents : res.contents.value;
        return new vscode.Hover(new vscode.MarkdownString(val));
      },
    }),
    vscode.languages.registerColorProvider(selector, {
      async provideDocumentColors(doc) {
        if (!client.ready) return [];
        const res = await client.request('textDocument/documentColor', {
          textDocument: { uri: doc.uri.toString() },
        });
        return (res || []).map((c) => new vscode.ColorInformation(
          toVsRange(c.range),
          new vscode.Color(c.color.red, c.color.green, c.color.blue, c.color.alpha)
        ));
      },
      async provideColorPresentations(color, ctx) {
        if (!client.ready) return [];
        const res = await client.request('textDocument/colorPresentation', {
          textDocument: { uri: ctx.document.uri.toString() },
          color: { red: color.red, green: color.green, blue: color.blue, alpha: color.alpha },
          range: {
            start: { line: ctx.range.start.line, character: ctx.range.start.character },
            end: { line: ctx.range.end.line, character: ctx.range.end.character },
          },
        });
        return (res || []).map((p) => new vscode.ColorPresentation(p.label));
      },
    }),
    vscode.languages.registerDocumentSymbolProvider(selector, {
      async provideDocumentSymbols(doc) {
        if (!client.ready) return [];
        const res = await client.request('textDocument/documentSymbol', {
          textDocument: { uri: doc.uri.toString() },
        });
        return (res || []).map(toVsSymbol);
      },
    }),
    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos) {
        if (!client.ready) return null;
        const res = await client.request('textDocument/definition', {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
        });
        if (!res || !res.uri || !res.range) return null;
        return new vscode.Location(vscode.Uri.parse(res.uri), toVsRange(res.range));
      },
    })
  );
}

function deactivate() {
  if (client) {
    client.stop();
    client = null;
  }
}

module.exports = { activate, deactivate };
