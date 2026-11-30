/** Whisper language codes offered in Settings (whisper knows ~100; these are the common ones). */
export const LANGUAGES: [string, string][] = [
  ["en", "English"], ["hi", "Hindi"], ["bn", "Bengali"], ["ta", "Tamil"], ["te", "Telugu"], ["mr", "Marathi"],
  ["gu", "Gujarati"], ["kn", "Kannada"], ["ml", "Malayalam"], ["pa", "Punjabi"], ["ur", "Urdu"], ["ne", "Nepali"],
  ["es", "Spanish"], ["fr", "French"], ["de", "German"], ["it", "Italian"], ["pt", "Portuguese"], ["nl", "Dutch"],
  ["sv", "Swedish"], ["da", "Danish"], ["no", "Norwegian"], ["fi", "Finnish"], ["pl", "Polish"], ["cs", "Czech"],
  ["ro", "Romanian"], ["hu", "Hungarian"], ["el", "Greek"], ["ru", "Russian"], ["uk", "Ukrainian"], ["tr", "Turkish"],
  ["ar", "Arabic"], ["he", "Hebrew"], ["fa", "Persian"], ["zh", "Chinese"], ["ja", "Japanese"], ["ko", "Korean"],
  ["id", "Indonesian"], ["ms", "Malay"], ["th", "Thai"], ["vi", "Vietnamese"], ["tl", "Tagalog"], ["sw", "Swahili"],
];

export const languageName = (code: string) => LANGUAGES.find(([c]) => c === code)?.[1] ?? code;
