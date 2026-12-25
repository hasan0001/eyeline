// The program of /Applications/Eyeline.app: opens the floating bar of the installed plugin.
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(void) {
    const char *home = getenv("HOME");
    char bar[1024];
    snprintf(bar, sizeof bar, "%s/.eyeline/plugin/eyeline/Eyeline.app/Contents/Helpers/Eyeline Bar.app", home ? home : "");
    execl("/usr/bin/open", "open", bar, (char *)NULL);
    return 1;
}
