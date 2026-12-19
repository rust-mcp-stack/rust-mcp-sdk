import { ensureWebMcpRegistered } from '../webmcp/register';

// Registers the site's WebMCP tools on page load, if the browser exposes modelContext.
if (typeof window !== 'undefined') {
  ensureWebMcpRegistered();
}
