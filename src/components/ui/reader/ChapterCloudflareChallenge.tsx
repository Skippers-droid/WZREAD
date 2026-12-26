import { Box, Typography, Button } from '@mui/material';

interface ChapterCloudflareChallengeProps {
  challengeUrl: string;
  isSolvingChallenge: boolean;
  onChallengeSolved: () => void;
}

export function ChapterCloudflareChallenge({
  challengeUrl,
  isSolvingChallenge,
  onChallengeSolved,
}: ChapterCloudflareChallengeProps) {
  return (
    <Box
      sx={{
        display: 'flex',
        height: '100vh',
        justifyContent: 'center',
        alignItems: 'center',
        bgcolor: 'background.default',
        flexDirection: 'column',
        gap: 2,
      }}
    >
      <Typography variant="h5" color="text.primary">
        Cloudflare Challenge
      </Typography>
      <Typography
        variant="body2"
        color="text.secondary"
        sx={{ maxWidth: 560, textAlign: 'center' }}
      >
        Please complete the Cloudflare verification below to access this chapter.
      </Typography>
      <Box
        sx={{
          width: '100%',
          maxWidth: 900,
          height: 600,
          borderRadius: 2,
          overflow: 'hidden',
          border: '1px solid',
          borderColor: 'divider',
        }}
      >
        <iframe
          src={`${challengeUrl}`}
          width="100%"
          height="100%"
          frameBorder="0"
          allow="cookies"
        />
      </Box>
      <Button
        variant="contained"
        onClick={onChallengeSolved}
        disabled={isSolvingChallenge}
        sx={{ mt: 2 }}
      >
        {isSolvingChallenge ? 'Verifying...' : 'I Have Solved It'}
      </Button>
      <Typography
        variant="caption"
        color="text.disabled"
        sx={{ mt: 1 }}
      >
        Once you complete the challenge, click the button above to save cookies and retry.
      </Typography>
    </Box>
  );
}
