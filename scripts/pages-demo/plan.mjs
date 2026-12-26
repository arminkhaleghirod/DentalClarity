// What the static demo records. Shared by record.mjs and pack.mjs.

/** Languages the app offers (dc-core `language::LANGUAGES`). */
const LANGUAGES = ["en", "es", "vi", "zh", "tl", "ar", "fr", "ko", "ru", "pt"];
/** The languages of the practice's patients, recorded at every level. */
const EVERY_LEVEL = ["en", "es", "vi"];

/** Recorded views, as `<language>-<level>`. Every language has Standard. */
export const VIEWS = LANGUAGES.flatMap((language) =>
  (EVERY_LEVEL.includes(language) ? ["simple", "standard", "detailed"] : ["standard"]).map(
    (level) => ({ language, level, name: `${language}-${level}` }),
  ),
);
export const BOOKLET_LANGUAGES = LANGUAGES;

/**
 * Narration is most of the site's size, so only some views have it: English
 * and Spanish at the Standard level for everyone, and Vietnamese for the
 * patient whose recorded language it is.
 */
export function narrated(patient, view) {
  return view === "en-standard" || view === "es-standard" || (patient === "10603" && view === "vi-standard");
}

/** Example questions offered in "Ask a question", by patient. */
const SHARED = ["Which of these will my insurance pay for?", "Should I take antibiotics before my visit?"];
export const QUESTIONS = {
  10482: [
    "Why do I need a crown after the root canal?",
    "What happens during a root canal?",
    "Will my tooth feel sore afterwards?",
    "My face is swollen and I have a fever. What should I do?",
    ...SHARED,
  ],
  10517: [
    "What is a dental implant?",
    "Why does the crown come later than the implant?",
    "What can I eat after the implant is placed?",
    ...SHARED,
  ],
  10603: [
    "What does a sealant do?",
    "Does a baby tooth really need a filling?",
    "Will the filling hurt my child?",
    ...SHARED,
  ],
  10655: [
    "How is a deep cleaning different from a normal cleaning?",
    "What is a gum maintenance visit for?",
    "Will my gums be sore afterwards?",
    ...SHARED,
  ],
  10702: [
    "What happens when the tooth is taken out?",
    "How do I look after a partial denture?",
    "What should I do in the first day after the extraction?",
    ...SHARED,
  ],
  10744: [
    "What is a bridge?",
    "Why are crowns needed on the teeth next to the gap?",
    "How do I clean under a bridge?",
    ...SHARED,
  ],
  10790: [
    "What makes this a surgical extraction?",
    "What will recovery be like?",
    "The bleeding won't stop after my extraction. What should I do?",
    ...SHARED,
  ],
  10811: [
    "What does a night guard do?",
    "How do I clean my night guard?",
    "How is the night guard made to fit?",
    ...SHARED,
  ],
};
