import { useState, useEffect } from 'react';
import { Box, CircularProgress } from '@mui/material';
import { invoke } from '@tauri-apps/api/core';
import { LanguageSetupPage } from './language';
import { StorageSetupPage } from './storage';
import { ExtensionSetupPage } from './extension';

export type SetupStep = 'language' | 'storage' | 'extension';

export function OnboardingSetup() {
  const [step, setStep] = useState<SetupStep>('language');
  const [loading, setLoading] = useState(true);
  const [initialized, setInitialized] = useState(false);

  useEffect(() => {
    checkAppState();
  }, []);

  const checkAppState = async () => {
    try {
      const result = await invoke<any>('get_app_state');
      setInitialized(!!result?.initialized);
      if (result?.initialized) {
        window.location.href = '/';
      }
    } catch (err) {
      console.error('Failed to check app state:', err);
      setInitialized(false);
    } finally {
      setLoading(false);
    }
  };

  const handleStepComplete = () => {
    if (step === 'language') {
      setStep('storage');
    } else if (step === 'storage') {
      setStep('extension');
    } else if (step === 'extension') {
      window.location.href = '/';
    }
  };

  const handleStepBack = () => {
    if (step === 'storage') {
      setStep('language');
    } else if (step === 'extension') {
      setStep('storage');
    }
  };

  if (loading) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: '100vh' }}>
        <CircularProgress />
      </Box>
    );
  }

  if (initialized) {
    return null;
  }

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', height: '100vh' }}>
      {step === 'language' ? (
        <LanguageSetupPage onComplete={handleStepComplete} />
      ) : step === 'storage' ? (
        <StorageSetupPage onComplete={handleStepComplete} onBack={handleStepBack} />
      ) : (
        <ExtensionSetupPage onComplete={handleStepComplete} onBack={handleStepBack} />
      )}
    </Box>
  );
}