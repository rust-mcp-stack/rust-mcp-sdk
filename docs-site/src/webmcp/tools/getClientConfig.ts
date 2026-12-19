import { optionalString } from '../assets';

const CLIENTS = ['claude-code', 'claude-desktop', 'cursor', 'vscode', 'codex'] as const;
type Client = (typeof CLIENTS)[number];

function validateName(value: string): string {
  if (!/^[A-Za-z0-9._-]{1,64}$/.test(value)) {
    throw new Error('server_name must match ^[A-Za-z0-9._-]{1,64}$');
  }
  return value;
}

function validateUrl(value: string | undefined): string {
  if (!value) throw new Error('url is required for http transport');
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    throw new Error('url must be a valid http(s) URL');
  }
  if (!['http:', 'https:'].includes(parsed.protocol)) throw new Error('url must use http or https');
  return parsed.toString();
}

export async function getClientConfig(args: Record<string, unknown>): Promise<string> {
  const clientInput = optionalString(args.client)?.toLowerCase() ?? 'claude-code';
  if (!CLIENTS.includes(clientInput as Client)) throw new Error(`client must be one of: ${CLIENTS.join(', ')}`);
  const client = clientInput as Client;
  const serverName = validateName(optionalString(args.server_name) ?? 'rust-mcp-server');
  const transport = optionalString(args.transport)?.toLowerCase() ?? 'stdio';
  if (transport !== 'stdio' && transport !== 'http') throw new Error('transport must be "stdio" or "http"');

  let config: Record<string, unknown>;
  let instructions: string;

  if (transport === 'stdio') {
    const command = optionalString(args.command) ?? serverName;
    const argsList = Array.isArray(args.args) ? args.args.map((a) => String(a)) : [];
    if (client === 'claude-code') {
      const cli = `claude mcp add --transport stdio ${JSON.stringify(serverName)} -- ${[command, ...argsList].join(' ')}`;
      config = { command: cli };
      instructions = 'Run the CLI command, or add the server block to your Claude Code MCP config.';
    } else if (client === 'claude-desktop' || client === 'cursor') {
      config = { mcpServers: { [serverName]: { command, args: argsList } } };
      instructions =
        client === 'cursor'
          ? 'Merge into .cursor/mcp.json in your project or ~/.cursor/mcp.json.'
          : 'Merge into claude_desktop_config.json (Claude Desktop settings → Developer → Edit Config).';
    } else if (client === 'vscode') {
      config = { servers: { [serverName]: { type: 'stdio', command, args: argsList } } };
      instructions = 'Merge into .vscode/mcp.json in your workspace.';
    } else {
      const cli = `codex mcp add ${JSON.stringify(serverName)} -- ${[command, ...argsList].join(' ')}`;
      config = { command: cli };
      instructions = 'Run the CLI command, or add a [mcp_servers."name"] block to ~/.codex/config.toml.';
    }
  } else {
    const url = validateUrl(optionalString(args.url) ?? 'http://localhost:8080/mcp');
    if (client === 'claude-code') {
      config = { command: `claude mcp add --transport http ${JSON.stringify(serverName)} ${JSON.stringify(url)}` };
      instructions = 'Run the CLI command to register the HTTP MCP server.';
    } else if (client === 'claude-desktop' || client === 'cursor') {
      config = { mcpServers: { [serverName]: { type: 'http', url } } };
      instructions =
        client === 'cursor'
          ? 'Merge into .cursor/mcp.json in your project or ~/.cursor/mcp.json.'
          : 'Merge into claude_desktop_config.json.';
    } else if (client === 'vscode') {
      config = { servers: { [serverName]: { type: 'http', url } } };
      instructions = 'Merge into .vscode/mcp.json in your workspace.';
    } else {
      config = { command: `codex mcp add ${JSON.stringify(serverName)} --url ${JSON.stringify(url)}` };
      instructions = 'Run the CLI command, or add a [mcp_servers."name"] block with url to ~/.codex/config.toml.';
    }
  }

  return JSON.stringify({ client, transport, server_name: serverName, config, instructions }, null, 2);
}
