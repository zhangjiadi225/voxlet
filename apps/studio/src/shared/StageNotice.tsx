import { useI18n } from './i18n';

export type StageIssue = 'webgpu' | 'missing' | { message: string };

export function StageNotice({ issue, retry }: { issue: StageIssue | null; retry: () => void }) {
  const { tr } = useI18n();
  if (!issue) return <div className="vx-stage-notice" role="status">{tr('Loading scene…', '正在载入场景…')}</div>;
  return <div className="vx-stage-notice" role="alert">
    {issue === 'webgpu'
      ? tr('WebGPU is unavailable. Check your browser and hardware acceleration.',
          '当前浏览器无法使用 WebGPU，请检查浏览器支持和硬件加速设置。')
      : issue === 'missing'
        ? tr('This work has no scene data.', '此作品缺少场景数据。')
        : <>
          <span title={issue.message}>{tr('Could not render this scene.', '场景渲染失败。')}</span>
          <button className="vx-btn" type="button" onClick={retry}>{tr('Retry', '重试')}</button>
        </>}
  </div>;
}
