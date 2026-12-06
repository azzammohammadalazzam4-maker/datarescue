# دليل المستخدم / User Guide

## 1. قبل أن تبدأ / Before you start

- تحليل الوسيط **للقراءة فقط**. لا يكتب DATARESCUE أي بايت على المصدر.
- لا تعمل أبداً على قرص يظهر عليه أعطال مادية. أنشئ صورة أولاً:
  `datarescue image \\.\D: --to D:\cases\disk.img`
- الاستعادة تحتاج **وجهة مختلفة**: قرص آخر أو مجلد على وحدة أخرى.

DATARESCUE never writes to the analysed source. Image failing media before any
recovery attempt, and always recover to a different volume.

## 2. الواجهة الرسومية / Desktop UI

```sh
datarescue serve            # http://127.0.0.1:8787
```

The interface is built around one flow: **choose a source → scan → save**.

| Screen | What it does |
| --- | --- |
| البداية / Home | what the app does, engine state, devices at a glance, start button |
| استعادة الملفات / Recover files | 3 steps: choose a device or image path, see what was found by format, save to a folder and read the verification result |
| الأجهزة / Devices | each disk with used/free space and health |
| أدوات / Tools | four tabs: repair a file, read a database, folder integrity, timeline |
| النسخ الاحتياطي / Backup | create a versioned copy, list versions, verified restore |
| السجل والتقارير / History & reports | recorded operations, HTML report preview |
| الإعدادات / Settings | language, light/dark theme, default save folder, text carving |

الواجهة تدعم العربية (RTL) والإنجليزية (LTR)، والوضع الليلي والنهاري، وتعمل
بالكامل دون اتصال.

## 3. سطر الأوامر / CLI

```sh
datarescue devices                          # volumes + write a list
datarescue analyze D:\image.img             # filesystem / file diagnosis
datarescue scan D:\image.img --limit 500    # candidates
datarescue recover D:\image.img --to E:\out # extract + verify
datarescue reconstruct E:\out\file.pdf --to E:\fixed
datarescue verify E:\fixed\file-rebuilt.pdf
datarescue db app.sqlite --export E:\db-out
datarescue dra broken.zip --to E:\dra
datarescue report D:\image.img --format html --out E:\report.html
```

### أمثلة مفيدة

```sh
# فحص صيغة محددة فقط
datarescue scan D:\image.img --formats pdf,jpg,png --limit 200

# معاينة دون كتابة
datarescue recover D:\image.img --to E:\out --dry-run

# استعادة فحص سلامة
datarescue integrity manifest D:\photos --out manifests\photos.json
datarescue integrity verify --manifest manifests\photos.json

# نسخة احتياطية تزايدية ثم استعادة
datarescue backup create D:\projects --label projects --root E:\backups
datarescue backup list --label projects --root E:\backups
datarescue restore --label projects --root E:\backups --to E:\restore
```

## 4. تصنيف نتائج التحقق / Verification classes

| Class | المعنى |
| --- | --- |
| `verified` | بنية صحيحة + تطابق بصمة معروفة (SHA-256) أو مرجع |
| `partially_recovered` | بنية جزئية صالحة، بعض البيانات مفقودة فعلياً |
| `recovered_unverified` | بنية صالحة، لكن لا توجد بصمة مرجعية تثبت التطابق |
| `failed` | لم تجتز التحقق البنيوي |

الاسم أو الامتداد لا يُعد دليلاً على نجاح الاستعادة.

## 5. عندما لا يمكن الاستعادة

سيقول DATARESCUE لماذا، مثال:

- `MP4_NO_INDEX`: فهرس `moov` مفقود ولا يمكن اختراعه.
- `PDF_NO_CATALOG`: كائن الكتالوج غير موجود؛ المحتوى قد يُستخرج لكن العارض قد يرفض الملف.
- `DB_NO_ROWS`: لا توجد صفحات قابلة لفك الترميز.
- `CORRUPT_ZERO_REGION`: منطقة مصفّرة بالكامل — البيانات استُبدلت فعلياً.

## 6. مسارات البيانات

| What | Where |
| --- | --- |
| settings | `%APPDATA%\DATARESCUE\settings.json` |
| history | `%APPDATA%\DATARESCUE\history\*.jsonl` |
| audit log | `%APPDATA%\DATARESCUE\audit\audit.jsonl` |
| reports | `%APPDATA%\DATARESCUE\reports\` |
| backups | `%APPDATA%\DATARESCUE\backups\` |

Override the root with `DATARESCUE_HOME`.
