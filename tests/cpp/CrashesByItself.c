/* What a plugin does on a thread of its own that nobody asked it for.
   SPDX-License-Identifier: GPL-3.0-or-later */
#if defined(_WIN32)
__declspec(dllexport)
#else
__attribute__((visibility("default")))
#endif
void crash_by_itself(void)
{
    volatile int* volatile nowhere = 0;
    *nowhere = 1;
    *nowhere = 2; /* not a jump: this function has to be on the stack */
}
