import { Box } from '@mui/material';
import { keyframes } from '@mui/material/styles';

const spinRing = keyframes`
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
`;

export function DownloadRing({ progress, stroke }: { progress: number; stroke: string }) {
  const r = 15;
  const c = 2 * Math.PI * r;
  return (
    <Box
      sx={{
        position: 'absolute',
        inset: 0,
        borderRadius: '50%',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        pointerEvents: 'none',
      }}
    >
      <Box
        component="svg"
        viewBox="0 0 40 40"
        sx={{ width: 40, height: 40, animation: `${spinRing} 1s linear infinite` }}
      >
        <circle
          cx={20}
          cy={20}
          r={r}
          fill="none"
          stroke={stroke}
          strokeWidth={3}
          strokeLinecap="round"
          strokeDasharray={c}
          strokeDashoffset={c * (1 - progress / 100)}
          transform="rotate(-90 20 20)"
          style={{ transition: 'stroke-dashoffset 0.4s linear' }}
        />
      </Box>
    </Box>
  );
}
