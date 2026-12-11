// Appearance controls for Workspace Settings.
// Persists appearance selection to `$TEAROOM_HOME/theme.toml`.
import { useState } from "react";
import { Select } from "../../components/Select";
import {
  saveThemeConfig,
  useThemeConfig,
  type Appearance,
} from "../../state/appearance";

export function ThemeSettings() {
  const config = useThemeConfig();
  const [feedback, setFeedback] = useState("");
  const [saveError, setSaveError] = useState("");

  async function update(patch: { appearance?: Appearance }) {
    setSaveError("");
    setFeedback("");
    const result = await saveThemeConfig(patch);
    if (!result.ok) {
      setSaveError(result.error || "Could not save theme.toml.");
    }
  }

  return (
    <div className="settings-row">
      <div className="settings-row-info">
        <label className="settings-label" htmlFor="settings-appearance">Appearance</label>
        <p className="settings-desc" role="status">
          {feedback || "Saved in theme.toml; optional [dark] and [light] overrides apply on top."}
        </p>
        {(saveError || config.error) && (
          <p className="error settings-feedback" role="alert">{saveError || config.error}</p>
        )}
      </div>
      <div className="settings-row-control">
        <Select
          id="settings-appearance"
          className="text-input"
          name="appearance"
          aria-label="Appearance"
          value={config.appearance}
          options={[
            { value: "system", label: "System" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
          onChange={(value) => { void update({ appearance: value as Appearance }); }}
        />
      </div>
    </div>
  );
}
