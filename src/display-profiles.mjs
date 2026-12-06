export const colorProfiles = {
  original: 'Original',
  grayscale: 'Grayscale',
  'black-white': 'Black and white',
  'two-bit': 'Two-bit silhouette',
  pocket: 'Pocket green',
  cga: 'CGA cyan and magenta',
  amber: 'Amber',
};

export const displayModes = {
  standard: 'Standard',
  ascii: 'ASCII (8 × 8)',
  pixel: 'Pixel display',
};

export function displayProfile(project) {
  const displayMode = project.displayMode ?? 'standard';
  if (typeof displayMode !== 'string' || !Object.hasOwn(displayModes, displayMode)) throw Error('Unknown display mode: '+displayMode);
  const colorProfile = project.colorProfile ?? (displayMode === 'pixel' ? 'black-white' : 'original');
  if (typeof colorProfile !== 'string' || !Object.hasOwn(colorProfiles, colorProfile)) throw Error('Unknown color profile: '+colorProfile);
  return {colorProfile, displayMode};
}
