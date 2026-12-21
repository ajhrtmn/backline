# Delay

Repeats the sound after a set time. Short repeats thicken, longer ones become echoes that fill the gaps between phrases.

```figure
caption Each repeat comes later and quieter
line 10,2 10,46
line 32,2 32,33
line 54,2 54,23
line 76,2 76,15
label 21,42 time
label 70,30 feedback
```

Try: Put it on a bus and send it only the last word of a line.

## length: Time

How long until the repeat. Under 40 ms you hear one thicker sound; over 100 ms you hear an echo.

Try: At 120 BPM a beat is 500 ms, so 250 is an eighth note. For other tempos divide 60,000 by the tempo.

## feedback: Feedback

How much of each repeat goes round again. More means more repeats; at 0 dB they never fade.

Try: Find the point where the echoes end just before the next line starts.

## mix: Mix

The balance between the original and the repeats. 0 is only the original, 1 only the repeats.

Try: On a send bus set this to 1, and set the amount with the send.
