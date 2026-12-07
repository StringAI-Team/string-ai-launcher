import anthropic from './anthropic.svg'
import chatgptLight from './chatgpt-light.svg'
import claude from './claude.svg'
import codex from './codex.svg'
import workbuddy from './workbuddy.png'

type LogoTheme = 'light' | 'dark'

const logos: Record<string, Record<LogoTheme, string>> = {
  codex: { light: chatgptLight, dark: codex },
  codex_desktop: { light: chatgptLight, dark: codex },
  claude_code: { light: claude, dark: claude },
  claude_desktop: { light: anthropic, dark: anthropic },
  workbuddy_cn: { light: workbuddy, dark: workbuddy },
}

export function clientLogo(id: string, theme: LogoTheme): string {
  return (logos[id] || logos.codex)[theme]
}
