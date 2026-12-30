UPDATE app_settings
SET value = 'A real-time shared sheet'
WHERE key IN ('site.tagline', 'site.footer') AND value = '一张实时的共享纸';
