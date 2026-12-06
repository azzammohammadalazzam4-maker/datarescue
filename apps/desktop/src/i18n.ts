// Bilingual copy. Arabic is the default; English mirrors every string.

import { createContext, useContext } from 'react'

export type Lang = 'ar' | 'en'

const dictionary: Record<string, [string, string]> = {
  // navigation
  'nav.home': ['البداية', 'Home'],
  'nav.recover': ['استعادة الملفات', 'Recover files'],
  'nav.devices': ['الأجهزة', 'Devices'],
  'nav.tools': ['أدوات', 'Tools'],
  'nav.backup': ['النسخ الاحتياطي', 'Backup'],
  'nav.history': ['السجل والتقارير', 'History & reports'],
  'nav.settings': ['الإعدادات', 'Settings'],

  // shell
  'app.offline': [
    'المحرك غير مشغّل. شغّله بالأمر التالي ثم أعد المحاولة.',
    'The engine is not running. Start it, then retry.',
  ],
  'app.retry': ['إعادة المحاولة', 'Retry'],
  'app.language': ['English', 'العربية'],
  'app.theme': ['الوضع الليلي', 'Dark mode'],

  // common
  'common.source': ['المصدر', 'Source'],
  'common.destination': ['الوجهة', 'Destination'],
  'common.scan': ['فحص', 'Scan'],
  'common.recover': ['استعادة', 'Recover'],
  'common.analyze': ['تحليل', 'Analyze'],
  'common.refresh': ['تحديث', 'Refresh'],
  'common.loading': ['جارٍ العمل…', 'Working…'],
  'common.empty': ['لا يوجد شيء بعد', 'Nothing yet'],
  'common.size': ['الحجم', 'Size'],
  'common.format': ['الصيغة', 'Format'],
  'common.status': ['الحالة', 'Status'],
  'common.path': ['المسار', 'Path'],
  'common.name': ['الاسم', 'Name'],
  'common.files': ['ملفات', 'files'],
  'common.details': ['التفاصيل', 'Details'],
  'common.findings': ['الملاحظات', 'Notes'],
  'common.back': ['السابق', 'Back'],
  'common.cancel': ['إلغاء', 'Cancel'],
  'common.browse': ['عرض', 'Browse'],
  'common.total': ['الإجمالي', 'Total'],
  'common.none': ['—', '—'],
  'common.language': ['اللغة', 'Language'],
  'common.theme': ['المظهر', 'Theme'],

  // home
  'home.hello': ['مرحباً بك في DATARESCUE', 'Welcome to DATARESCUE'],
  'home.subtitle': [
    'استعد ملفاتك المفقودة من صورة قرص أو وسيط تخزين — بخطوات بسيطة، ودون الكتابة على المصدر.',
    'Recover lost files from a disk image or a storage device — in a few simple steps, without writing to the source.',
  ],
  'home.start': ['ابدأ الاستعادة', 'Start recovery'],
  'home.devices': ['جهاز', 'devices'],
  'home.engine': ['المحرك', 'Engine'],
  'home.ready': ['جاهز', 'Ready'],
  'home.offline': ['غير مشغّل', 'Offline'],
  'home.destination': ['مجلد الحفظ الافتراضي', 'Default save folder'],
  'home.safety': [
    'كل التحليل للقراءة فقط، والاستعادة تُكتب إلى مجلد منفصل، وكل ملف يُتحقق منه بعد الحفظ.',
    'All analysis is read-only, recovered data goes to a separate folder, and every file is verified after saving.',
  ],

  // recover wizard
  'recover.title': ['استعادة الملفات', 'Recover files'],
  'recover.subtitle': [
    'اختر ما تريد الفحص، اطّلع على ما أمكن العثور عليه، ثم احفظه في مكان آمن.',
    'Pick what to scan, see what could be found, then save it somewhere safe.',
  ],
  'recover.step.choose': ['اختر المصدر', 'Choose source'],
  'recover.step.scan': ['الفحص', 'Scan'],
  'recover.step.save': ['الحفظ', 'Save'],
  'recover.fromDevice': ['من جهاز', 'From a device'],
  'recover.orPath': ['أو مسار صورة القرص', 'Or a disk image path'],
  'recover.chooseDevice': ['اختر جهازاً', 'Choose a device'],
  'recover.pathPlaceholder': ['مثال: D:\\cases\\disk.img', 'e.g. D:\\cases\\disk.img'],
  'recover.scanNow': ['افحص الآن', 'Scan now'],
  'recover.found': ['تم العثور على', 'Found'],
  'recover.nothing': [
    'لم يُعثر على ملفات قابلة للاستعادة في هذه المنطقة. هذا نتيجة حقيقية وليست خطأ.',
    'No recoverable files were found in this area. That is a real result, not an error.',
  ],
  'recover.scanAgain': ['فحص مصدر آخر', 'Scan another source'],
  'recover.where': ['أين تحفظ الملفات؟', 'Where should the files go?'],
  'recover.whereHint': [
    'اختر مجلداً على قرص مختلف عن المصدر.',
    'Choose a folder on a disk different from the source.',
  ],
  'recover.go': ['استعد الآن', 'Recover now'],
  'recover.done': ['تمت الاستعادة', 'Recovery finished'],
  'recover.verified': ['تم التحقق', 'Verified'],
  'recover.partial': ['جزئي', 'Partial'],
  'recover.failed': ['فشل', 'Failed'],
  'recover.count': ['العدد', 'Count'],

  // devices
  'devices.title': ['الأجهزة', 'Devices'],
  'devices.subtitle': [
    'الأقراص المتاحة على هذا الجهاز. التحليل لا يكتب عليها أبداً.',
    'Disks available on this machine. Analysis never writes to them.',
  ],
  'devices.health': ['السلامة', 'Health'],
  'devices.free': ['متاح', 'free'],
  'devices.none': ['لم يتم العثور على أجهزة.', 'No devices found.'],

  // tools
  'tools.title': ['أدوات', 'Tools'],
  'tools.subtitle': [
    'إصلاح ملف تالف، قراءة قاعدة بيانات، فحص سلامة مجلد، أو ترتيب زمني.',
    'Repair a damaged file, read a database, check a folder, or build a timeline.',
  ],
  'tools.repair': ['إصلاح ملف', 'Repair a file'],
  'tools.db': ['قاعدة بيانات', 'Database'],
  'tools.integrity': ['سلامة مجلد', 'Folder integrity'],
  'tools.forensics': ['الجدول الزمني', 'Timeline'],
  'tools.repairHint': [
    'اختر ملفاً تالفاً. سيُعاد بناء الحاوية من البقايا الحقيقية ثم يُتحقق من الناتج.',
    'Pick a damaged file. The container is rebuilt from real survivors, then the result is verified.',
  ],
  'tools.dbHint': ['قراءة صفحات SQLite والجداول القابلة للاستخراج.', 'Read SQLite pages and salvageable tables.'],
  'tools.integrityHint': [
    'بصمة SHA-256 لكل ملف، مع كشف الملفات المكررة.',
    'A SHA-256 fingerprint per file, plus duplicate detection.',
  ],
  'tools.forensicsHint': [
    'ترتيب زمني للقراءة فقط لملفات مجلد.',
    'A read-only chronological view of a folder.',
  ],
  'tools.repaired': ['نُفّذت العملية', 'Done'],
  'tools.notPossible': ['لا يمكن الإصلاح', 'Cannot repair'],
  'tools.duplicates': ['ملفات مكررة', 'Duplicate files'],
  'tools.events': ['حدث', 'events'],
  'tools.tables': ['جداول', 'tables'],

  // backup
  'backup.title': ['النسخ الاحتياطي', 'Backup'],
  'backup.subtitle': [
    'نسخ تزايدي بإصدارات، مع التحقق من كل ملف عند الاستعادة.',
    'Incremental, versioned copies, with every file verified on restore.',
  ],
  'backup.create': ['أنشئ نسخة', 'Create a copy'],
  'backup.versions': ['الإصدارات', 'Versions'],
  'backup.restore': ['استعادة نسخة', 'Restore a version'],
  'backup.to': ['إلى مجلد', 'To folder'],
  'backup.label': ['اسم النسخة', 'Backup name'],
  'backup.root': ['مجلد النسخ', 'Backup folder'],
  'backup.restored': ['تمت استعادة', 'Restored'],

  // history
  'history.title': ['السجل والتقارير', 'History & reports'],
  'history.ops': ['سجل العمليات', 'Operations'],
  'history.report': ['تقرير', 'Report'],
  'history.opsHint': ['كل عملية فحص أو استعادة أو نسخ تُسجّل هنا.', 'Every scan, recovery and backup is recorded here.'],
  'history.reportHint': [
    'اختر ملفاً لإنشاء تقرير HTML كامل عنه.',
    'Pick a file to build a full HTML report about it.',
  ],
  'history.generate': ['أنشئ التقرير', 'Build report'],

  // settings
  'settings.title': ['الإعدادات', 'Settings'],
  'settings.subtitle': ['اللغة والمظهر ومجلد الحفظ الافتراضي.', 'Language, appearance and default save folder.'],
  'settings.destination': ['مجلد الحفظ الافتراضي', 'Default save folder'],
  'settings.appearance': ['المظهر واللغة', 'Appearance & language'],
  'settings.options': ['خيارات الاستعادة', 'Recovery options'],
  'settings.textCarving': ['استخراج النصوص أيضاً', 'Also carve plain text'],
  'settings.save': ['حفظ', 'Save'],
  'settings.saved': ['تم الحفظ', 'Saved'],
  'settings.safety': [
    'تُسجَّل كل عملية تغيير في سجل التدقيق، ولا يمكن الكتابة على المصدر.',
    'Every mutating operation is written to the audit log; the source is never written to.',
  ],

  // errors
  'err.engine': ['تعذر الوصول إلى المحرك.', 'Could not reach the engine.'],
}

export function translate(lang: Lang, key: string): string {
  const entry = dictionary[key]
  if (!entry) return key
  return lang === 'ar' ? entry[0] : entry[1]
}

type I18nValue = { lang: Lang; t: (key: string) => string; dir: 'rtl' | 'ltr' }

export const I18nContext = createContext<I18nValue>({
  lang: 'ar',
  t: (key) => translate('ar', key),
  dir: 'rtl',
})

export function useI18n(): I18nValue {
  return useContext(I18nContext)
}
