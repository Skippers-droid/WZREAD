export interface ManifestExtension {
  name: string;
  id: string;
  version: string;
  description: string;
  author: string;
  cover: string | null;
  isActive: boolean;
  isLoaded: boolean;
  download_status: string;
  kind: string;
  source_name: string;
  source_id?: string | number;
}