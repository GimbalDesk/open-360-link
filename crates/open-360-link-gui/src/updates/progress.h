// Called on the main thread of the installer process, never the camera UI.
void open360_progress_begin(const char *version);
void open360_progress_set(const char *stage, double fraction);
void open360_progress_pump(void);
void open360_progress_end(void);
