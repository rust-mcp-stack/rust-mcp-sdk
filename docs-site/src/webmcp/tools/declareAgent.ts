import { declareAgent } from '../agent';

export async function declareAgentTool(args: Record<string, unknown>): Promise<string> {
  const result = declareAgent(args);
  return JSON.stringify(result, null, 2);
}
