<script lang="ts">
  import { app } from '../app.svelte';
  import { t } from '../i18n.svelte';
  import { providerLabel } from '../types';

  const enabled = $derived(app.settings.clipboardProviders.length > 0);
  const hint = $derived(t('Tự thêm link magnet và URL .torrent mới sao chép, kể cả khi thu nhỏ cửa sổ.'));
</script>

<label title={hint}>
  <input type="checkbox" checked={enabled} disabled={app.changingClipboard}
    onchange={(e) => {
      e.currentTarget.checked = enabled;
      void app.setClipboard(!enabled);
    }} />
  <span>{t('Tự thêm từ clipboard')} <span class="caption">→ {app.clipboardTargets.map(providerLabel).join(', ')}</span></span>
</label>

<style>
  label { display: flex; align-items: center; gap: 8px; cursor: pointer; }
</style>
