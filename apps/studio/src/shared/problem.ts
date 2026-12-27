/** Keep validation independent of React and preserve the cue location for both languages. */
export class ProjectProblem extends Error {
  readonly zh: string;

  constructor(en: string, zh: string) {
    super(en);
    this.zh = zh;
  }
}

export function problemText(error: unknown, lang: 'zh' | 'en') {
  if (lang === 'zh' && error instanceof ProjectProblem) return error.zh;
  return error instanceof Error ? error.message : String(error);
}

export function cueProblem(index: number, time: number, error: unknown) {
  return new ProjectProblem(
    `Cue #${index + 1} · ${time} ms · ${problemText(error, 'en')}`,
    `第 ${index + 1} 条事件 · ${time} 毫秒 · ${problemText(error, 'zh')}`,
  );
}
