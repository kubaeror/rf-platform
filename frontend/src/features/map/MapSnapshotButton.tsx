/**
 * Backwards-compatible alias for {@link MapExportControl}; the map renders a
 * single PNG export control so the old name and the brief's MapExportControl
 * never produce duplicate buttons.
 */
export {
  MapExportControl as MapSnapshotButton,
  type MapExportControlProps as MapSnapshotButtonProps,
} from './MapExportControl'
