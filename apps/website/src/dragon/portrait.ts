const query = new URLSearchParams(location.search);
const preview = query.has('study')
  ? import('./study').then(({ study }) => study())
  : import('./study/playback').then(({ playback }) => playback());
preview.catch(error => {
  const status = document.querySelector('p')!;
  status.hidden = false;
  status.textContent = '无法启动实时角色预览。请确认浏览器支持 WebGPU 后刷新重试。';
  document.querySelector('nav')!.hidden = true;
  console.error(error);
});
