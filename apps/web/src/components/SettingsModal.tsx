import React, { useEffect, useState } from 'react';
import { HardDrive, KeyRound, ShieldCheck, X } from 'lucide-react';
import type { AppLang } from '../engine/types';
import { getSavedGeminiApiKey, saveGeminiApiKey } from '../engine/aiBoost';
import { isOpfsSupported } from '../storage/opfsStore';
import { TEXT } from '../i18n';

interface SettingsModalProps {
  lang: AppLang;
  open: boolean;
  onClose: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({ lang, open, onClose }) => {
  const t = TEXT[lang];
  const [apiKey, setApiKey] = useState('');
  const [savedMsg, setSavedMsg] = useState('');
  const [opfsOk, setOpfsOk] = useState<boolean | null>(null);

  useEffect(() => {
    if (open) {
      setApiKey(getSavedGeminiApiKey());
      setSavedMsg('');
      isOpfsSupported().then(setOpfsOk);
    }
  }, [open]);

  if (!open) return null;

  const handleSave = (e: React.FormEvent) => {
    e.preventDefault();
    saveGeminiApiKey(apiKey);
    setSavedMsg(t.settingsSaved);
    setTimeout(() => setSavedMsg(''), 2500);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
      <div className="w-full max-w-md rounded-2xl bg-white p-6 shadow-2xl ring-1 ring-slate-200">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-5 w-5 text-indigo-600" />
            <h2 className="text-lg font-semibold text-slate-900">{t.settingsTitle}</h2>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
            aria-label={t.close}
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="mt-5 rounded-xl bg-slate-50 p-3.5 ring-1 ring-slate-200/80">
          <div className="flex items-center gap-2 text-sm font-medium text-slate-700">
            <HardDrive className="h-4 w-4 text-emerald-600" />
            <span>{t.storageInfo}</span>
          </div>
          <p className="mt-1 text-xs text-slate-600">
            {opfsOk === null ? '...' : opfsOk ? t.opfsActive : t.idbFallback}
          </p>
        </div>

        <form onSubmit={handleSave} className="mt-5 space-y-3">
          <label className="block text-sm font-medium text-slate-800">
            <span className="inline-flex items-center gap-1.5">
              <KeyRound className="h-4 w-4 text-amber-600" />
              {t.geminiKeyLabel}
            </span>
          </label>
          <input
            type="password"
            value={apiKey}
            onChange={(e) => setApiKey(e.target.value)}
            placeholder="AIza..."
            className="w-full rounded-xl border border-slate-300 bg-white px-3.5 py-2.5 text-sm text-slate-900 outline-none focus:border-indigo-500 focus:ring-2 focus:ring-indigo-500/20"
            autoComplete="off"
          />
          <p className="text-xs leading-relaxed text-slate-500">{t.geminiKeyHelp}</p>

          {savedMsg && (
            <p className="rounded-lg bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-700">
              {savedMsg}
            </p>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-xl px-4 py-2 text-sm font-medium text-slate-600 hover:bg-slate-100"
            >
              {t.close}
            </button>
            <button
              type="submit"
              className="rounded-xl bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
            >
              {t.saveSettings}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
