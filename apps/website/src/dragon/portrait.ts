const query = new URLSearchParams(location.search);
const preview = query.has('study')
  ? import('./study').then(({ study }) => study())
  : import('./study/playback').then(({ playback }) => playback());
preview.catch(error => {
  const status = document.querySelector('p')!;
  status.hidden = false;
  status.textContent = '角色预览需要支持 WebGPU 的浏览器。可返回官网观看兼容动画。';
  document.querySelector('nav')!.hidden = true;
  console.error(error);
});
