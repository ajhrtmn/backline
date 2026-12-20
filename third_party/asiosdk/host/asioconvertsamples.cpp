//------------------------------------------------------------------------
// Project     : ASIO SDK
//
// Category    : Helpers
// Filename    : host/asioconvertsamples.cpp
// Created by  : Steinberg, 05/1996
// Description : Steinberg Audio Stream I/O Helpers
//
//-----------------------------------------------------------------------------
// LICENSE
// (c) 2026, Steinberg Media Technologies GmbH, All Rights Reserved
//-----------------------------------------------------------------------------
// Redistribution and use in source and binary forms, with or without modification,
// are permitted provided that the following conditions are met:
//
//   * Redistributions of source code must retain the above copyright notice,
//     this list of conditions and the following disclaimer.
//   * Redistributions in binary form must reproduce the above copyright notice,
//     this list of conditions and the following disclaimer in the documentation
//     and/or other materials provided with the distribution.
//   * Neither the name of the Steinberg Media Technologies nor the names of its
//     contributors may be used to endorse or promote products derived from this
//     software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
// WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
// IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT,
// INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING,
// BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
// DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
// LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE
// OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE  OF THIS SOFTWARE, EVEN IF ADVISED
// OF THE POSSIBILITY OF SUCH DAMAGE.
//-----------------------------------------------------------------------------

#include "asioconvertsamples.h"
#include "ginclude.h"

#if MAC
#define TRUNCATE 0

#elif ASIO_CPU_X86 || ASIO_CPU_SPARC || ASIO_CPU_MIPS
#define TRUNCATE 1
#undef MAXFLOAT
#define MAXFLOAT 0x7fffff00L
#endif

//-----------------------------------------------------------------------------
ASIOConvertSamples::ASIOConvertSamples ()
{
}

//-----------------------------------------------------------------------------
// mono
//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertMono8Unsigned (int32_t* source, uint8_t* dest, int32_t frames)
{
	uint8_t* c = (uint8_t*)source;
	uint8_t a;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = c[3];
#else
		a = c[0];
#endif
		c += 4;
		a -= 0x80U;
		*++dest = a;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertMono8 (int32_t* source, int8_t* dest, int32_t frames)
{
	int8_t* c = (int8_t*)source;
	int8_t a;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = c[3];
#else
		a = c[0];
#endif
		c += 4;
		*++dest = a;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertMono16 (int32_t* source, int16_t* dest, int32_t frames)
{
#if ASIO_LITTLE_ENDIAN
	int8_t* s = (int8_t*)source;
	int8_t* d = (int8_t*)dest;
	while (--frames >= 0)
	{
		*d++ = s[3]; // dest big endian, msb first
		*d++ = s[2];
		s += 4;
	}
#else
	int32_t l;

	source--;
	dest--;
	while (--frames >= 0)
	{
		l = *++source;
		*++dest = (int16_t)(l >> 16);
	}
#endif
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertMono24 (int32_t* source, int8_t* dest, int32_t frames)
{
	// work with chars in order to prevent misalignments
	int8_t* s = (int8_t*)source;
	int8_t a, b, c;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = s[3]; // msb
		b = s[2];
		c = s[1]; // lsb
#else
		a = s[0];
		b = s[1];
		c = s[2];
#endif
		s += 4;
		*++dest = a; // big endian, msb first
		*++dest = b;
		*++dest = c;
	}
}

// small endian

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertMono16SmallEndian (int32_t* source, int16_t* dest, int32_t frames)
{
	int8_t* s = (int8_t*)source;
	int8_t* d = (int8_t*)dest;
	int8_t a, b;

	d--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = s[3];
		b = s[2];
#else
		a = s[0];
		b = s[1];
#endif
		s += 4;
		*++d = b; // dest small endian, lsb first
		*++d = a;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertMono24SmallEndian (int32_t* source, int8_t* dest, int32_t frames)
{
	// work with chars in order to prevent misalignments
	int8_t* s = (int8_t*)source;
	int8_t a, b, c;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = s[3];
		b = s[2];
		c = s[1];
#else
		a = s[0];
		b = s[1];
		c = s[2];
#endif
		s += 4;
		*++dest = c; // lsb first
		*++dest = b;
		*++dest = a;
	}
}

//-----------------------------------------------------------------------------
// stereo interleaved
 //-----------------------------------------------------------------------------
 void ASIOConvertSamples::convertStereo8InterleavedUnsigned (int32_t* left, int32_t* right, uint8_t* dest,
                                                             int32_t frames)
 {
 	uint8_t* cl = (uint8_t*)left;
 	uint8_t* cr = (uint8_t*)right;
 	uint8_t a, b;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = cl[3];
		b = cr[3];
#else
		a = cl[0];
		b = cr[0];
#endif
		cl += 4;
		cr += 4;
		a -= 0x80U;
		b -= 0x80U;
		*++dest = a;
		*++dest = b;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo8Interleaved (int32_t* left, int32_t* right, int8_t* dest,
                                                    int32_t frames)
{
	int8_t* cl = (int8_t*)left;
	int8_t* cr = (int8_t*)right;
	int8_t a, b;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = cl[3];
		b = cr[3];
#else
		a = cl[0];
		b = cr[0];
#endif
		cl += 4;
		cr += 4;
		*++dest = a;
		*++dest = b;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo16Interleaved (int32_t* left, int32_t* right, int16_t* dest,
                                                     int32_t frames)
{
#if ASIO_LITTLE_ENDIAN
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t* d = (int8_t*)dest;
	while (--frames >= 0)
	{
		*d++ = sl[3]; // msb first
		*d++ = sl[2];
		*d++ = sr[3];
		*d++ = sr[2];
		sl += 4;
		sr += 4;
	}
#else
	int32_t l, r;

	left--;
	right--;
	dest--;
	while (--frames >= 0)
	{
		l = *++left;
		r = *++right;
		*++dest = (int16_t)(l >> 16);
		*++dest = (int16_t)(r >> 16);
	}
#endif
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo24Interleaved (int32_t* left, int32_t* right, int8_t* dest,
                                                     int32_t frames)
{
	// work with chars in order to prevent misalignments
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t al, bl, cl, ar, br, cr;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		al = sl[3];
		bl = sl[2];
		cl = sl[1];
		ar = sr[3];
		br = sr[2];
		cr = sr[1];
#else
		al = sl[0];
		bl = sl[1];
		cl = sl[2];
		ar = sr[0];
		br = sr[1];
		cr = sr[2];
#endif
		sl += 4;
		sr += 4;
		*++dest = al;
		*++dest = bl;
		*++dest = cl;
		*++dest = ar;
		*++dest = br;
		*++dest = cr;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo16InterleavedSmallEndian (int32_t* left, int32_t* right,
                                                                int16_t* dest, int32_t frames)
{
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t* d = (int8_t*)dest;
	int8_t al, bl, ar, br;

	d--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		al = sl[3];
		bl = sl[2];
		ar = sr[3];
		br = sr[2];
#else
		al = sl[0];
		bl = sl[1];
		ar = sr[0];
		br = sr[1];
#endif
		sl += 4;
		sr += 4;
		*++d = bl; // lsb first
		*++d = al;
		*++d = br;
		*++d = ar;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo24InterleavedSmallEndian (int32_t* left, int32_t* right, int8_t* dest,
                                                                int32_t frames)
{
	// work with chars in order to prevent misalignments
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t al, bl, cl, ar, br, cr;

	dest--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		al = sl[3];
		bl = sl[2];
		cl = sl[1];
		ar = sr[3];
		br = sr[2];
		cr = sr[1];
#else
		al = sl[0];
		bl = sl[1];
		cl = sl[2];
		ar = sr[0];
		br = sr[1];
		cr = sr[2];
#endif
		sl += 4;
		sr += 4;
		*++dest = cl;
		*++dest = bl;
		*++dest = al;
		*++dest = cr;
		*++dest = br;
		*++dest = ar;
	}
}

//-----------------------------------------------------------------------------
// stereo split
//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo8Unsigned (int32_t* left, int32_t* right, uint8_t* dLeft, uint8_t* dRight,
                                                 int32_t frames)
{
	uint8_t* cl = (uint8_t*)left;
	uint8_t* cr = (uint8_t*)right;
	uint8_t a, b;

	dLeft--;
	dRight--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = cl[3];
		b = cr[3];
#else
		a = cl[0];
		b = cr[0];
#endif
		cl += 4;
		cr += 4;
		a -= 0x80U;
		b -= 0x80U;
		*++dLeft = a;
		*++dRight = b;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo8 (int32_t* left, int32_t* right, int8_t* dLeft, int8_t* dRight,
                                         int32_t frames)
{
	int8_t* cl = (int8_t*)left;
	int8_t* cr = (int8_t*)right;
	int8_t a, b;

	dLeft--;
	dRight--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = cl[3];
		b = cr[3];
#else
		a = cl[0];
		b = cr[0];
#endif
		cl += 4;
		cr += 4;
		*++dLeft = a;
		*++dRight = b;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo16 (int32_t* left, int32_t* right, int16_t* dLeft, int16_t* dRight,
                                          int32_t frames)
{
#if ASIO_LITTLE_ENDIAN
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t* dl = (int8_t*)dLeft;
	int8_t* dr = (int8_t*)dRight;
	while (--frames >= 0)
	{
		*dl++ = sl[3]; // msb first
		*dl++ = sl[2];
		*dr++ = sr[3];
		*dr++ = sr[2];
		sl += 4;
		sr += 4;
	}
#else
	int32_t l, r;

	left--;
	right--;
	dLeft--;
	dRight--;
	while (--frames >= 0)
	{
		l = *++left;
		r = *++right;
		*++dLeft = (int16_t)(l >> 16);
		*++dRight = (int16_t)(r >> 16);
	}
#endif
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo24 (int32_t* left, int32_t* right, int8_t* dLeft, int8_t* dRight,
                                          int32_t frames)
{
	// work with chars in order to prevent misalignments
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t al, bl, cl, ar, br, cr;

	dLeft--;
	dRight--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		al = sl[3];
		bl = sl[2];
		cl = sl[1];
		ar = sr[3];
		br = sr[2];
		cr = sr[1];
#else
		al = sl[0];
		bl = sl[1];
		cl = sl[2];
		ar = sr[0];
		br = sr[1];
		cr = sr[2];
#endif
		sl += 4;
		sr += 4;
		*++dLeft = al;
		*++dLeft = bl;
		*++dLeft = cl;
		*++dRight = ar;
		*++dRight = br;
		*++dRight = cr;
	}
}

//-----------------------------------------------------------------------------
// small endian
//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo16SmallEndian (int32_t* left, int32_t* right, int16_t* dLeft,
                                                     int16_t* dRight, int32_t frames)
{
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t* dl = (int8_t*)dLeft;
	int8_t* dr = (int8_t*)dRight;
	int8_t al, bl, ar, br;

	dl--;
	dr--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		al = sl[3];
		bl = sl[2];
		ar = sr[3];
		br = sr[2];
#else
		al = sl[0];
		bl = sl[1];
		ar = sr[0];
		br = sr[1];
#endif
		sl += 4;
		sr += 4;
		*++dl = bl;
		*++dl = al;
		*++dr = br;
		*++dr = ar;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::convertStereo24SmallEndian (int32_t* left, int32_t* right, int8_t* dLeft,
                                                     int8_t* dRight, int32_t frames)
{
	// work with chars in order to prevent misalignments
	int8_t* sl = (int8_t*)left;
	int8_t* sr = (int8_t*)right;
	int8_t al, bl, cl, ar, br, cr;

	dLeft--;
	dRight--;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		al = sl[3];
		bl = sl[2];
		cl = sl[1];
		ar = sr[3];
		br = sr[2];
		cr = sr[1];
#else
		al = sl[0];
		bl = sl[1];
		cl = sl[2];
		ar = sr[0];
		br = sr[1];
		cr = sr[2];
#endif
		sl += 4;
		sr += 4;
		*++dLeft = cl;
		*++dLeft = bl;
		*++dLeft = al;
		*++dRight = cr;
		*++dRight = br;
		*++dRight = ar;
	}
}

//-----------------------------------------------------------------------------
// in place integer conversions
//-----------------------------------------------------------------------------
void ASIOConvertSamples::int32msb16to16inPlace (int32_t* in, int32_t frames)
{
	int16_t* d1 = (int16_t*)in;
	int16_t* out = d1;
#if ASIO_LITTLE_ENDIAN
	d1++;
#endif
	while (--frames >= 0)
	{
		*out++ = *d1;
		d1 += 2;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int32lsb16to16inPlace (int32_t* in, int32_t frames)
{
	int16_t* d1 = (int16_t*)in;
	int16_t* out = d1;
#if !ASIO_LITTLE_ENDIAN
	d1++;
#endif
	while (--frames >= 0)
	{
		*out++ = *d1;
		d1 += 2;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int32msb16shiftedTo16inPlace (int32_t* in, int32_t frames, int32_t shift)
{
	int16_t* out = (int16_t*)in;
	while (--frames >= 0)
		*out++ = (int16_t)(*in++ >> shift);
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int24msbto16inPlace (uint8_t* in, int32_t frames)
{
	int16_t a;
	int16_t* out = (int16_t*)in;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = (int16_t)in[2];
		a <<= 8;
		a |= (in[1] & 0xff);
#else
		a = (int16_t)in[0];
		a <<= 8;
		a |= (in[1] & 0xff);
#endif
		*out++ = a;
		in += 3;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::shift32 (void* buffer, int32_t shiftAmount, int32_t targetByteWidth,
                                  bool revertEndian, int32_t sampleFrames)
{
	int32_t a;
	int32_t frames = sampleFrames;
	int32_t* source = (int32_t*)buffer;
	if (revertEndian)
	{
		reverseEndian (buffer, 4, sampleFrames);
		revertEndian = false;
	}

	if (targetByteWidth == 2)
	{
		int16_t* dest = (int16_t*)buffer;
		int16_t* al = (int16_t*)&a;
#if ASIO_LITTLE_ENDIAN
		al++;
#endif
		while (--frames >= 0)
		{
			a = *source++;
			a <<= shiftAmount;
			*dest++ = *al;
		}
	}

	else if (targetByteWidth == 3)
	{
		char* dest = (char*)buffer;
		char* aa = (char*)&a;
		while (--frames >= 0)
		{
			a = *source++;
			a <<= shiftAmount;
#if ASIO_LITTLE_ENDIAN
			dest[0] = aa[1]; // lsb
			dest[1] = aa[2];
			dest[2] = aa[3]; // msb
#else
			dest[0] = aa[0]; // msb
			dest[1] = aa[1];
			dest[2] = aa[2]; // lsb
#endif
			dest += 3;
		}
	}

	else if (targetByteWidth == 4)
	{
		int32_t* dest = source;
		while (--frames >= 0)
			*dest++ = *source++ << shiftAmount;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::reverseEndian (void* buffer, int32_t byteWidth, int32_t frames)
{
	int8_t* a = (int8_t*)buffer;
	int8_t c;
	if (byteWidth == 2)
	{
		while (--frames >= 0)
		{
			c = a[0];
			a[0] = a[1];
			a[1] = c;
			a += 2;
		}
	}
	else if (byteWidth == 3)
	{
		while (--frames >= 0)
		{
			c = a[0];
			a[0] = a[2];
			a[2] = c;
			a += 3;
		}
	}
	else if (byteWidth == 4)
	{
		while (--frames >= 0)
		{
			c = a[0];
			a[0] = a[3];
			a[3] = c;
			c = a[1];
			a[1] = a[2];
			a[2] = c;
			a += 4;
		}
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int32to16inPlace (void* buffer, int32_t frames)
{
	int16_t* in = (int16_t*)buffer;
	int16_t* out = in;
#if ASIO_LITTLE_ENDIAN
	in++;
#endif
	while (--frames >= 0)
	{
		*out++ = *in;
		in += 2;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int24to16inPlace (void* buffer, int32_t frames)
{
	int8_t* from = (int8_t*)buffer;
	int8_t* to = from;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		to[0] = from[1];
		to[1] = from[2];
#else
		to[0] = from[0];
		to[1] = from[1];
#endif
		from += 3;
		to += 2;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int32to24inPlace (void* buffer, int32_t frames)
{
	int32_t* in = (int32_t*)buffer;
	int8_t* out = (int8_t*)buffer;
	int32_t a;
	while (--frames >= 0)
	{
		a = *in++;
		a >>= 8; // 32->24
#if ASIO_LITTLE_ENDIAN
		out[0] = (int8_t)a; // lsb
		a >>= 8;
		out[1] = (int8_t)a;
		a >>= 8;
		out[2] = (int8_t)a;
#else
		out[2] = (int8_t)a; // lsb
		a >>= 8;
		out[1] = (int8_t)a;
		a >>= 8;
		out[0] = (int8_t)a;
#endif
		out += 3;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int16to24inPlace (void* buffer, int32_t frames)
{
	int8_t* in = (int8_t*)buffer;
	int8_t* out = (int8_t*)buffer;
	in += frames * 2;
	out += frames * 3;
	while (--frames >= 0)
	{
		out -= 3;
		in -= 2;
#if ASIO_LITTLE_ENDIAN
		out[2] = in[1]; // msb
		out[1] = in[0]; // lsb
		out[0] = 0;
#else
		out[2] = 0;
		out[1] = in[1]; // lsb
		out[0] = in[0]; // msb
#endif
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int24to32inPlace (void* buffer, int32_t frames)
{
	int32_t a, b, c;
	int8_t* in = (int8_t*)buffer;
	int32_t* out = (int32_t*)buffer;
	in += (frames * 3);
	out += frames;
	while (--frames >= 0)
	{
#if ASIO_LITTLE_ENDIAN
		a = (int32_t)in[-1]; // msb
		b = (int32_t)in[-2];
		c = (int32_t)in[-3];
#else
		a = (int32_t)in[-3]; // msb
		b = (int32_t)in[-2];
		c = (int32_t)in[-1];
#endif
		a <<= 24;
		b <<= 16;
		b &= 0x00ff0000;
		a |= b;
		c <<= 8;
		c &= 0x0000ff00;
		a |= c;
		*--out = a;
		in -= 3;
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::int16to32inPlace (void* buffer, int32_t frames)
{
	int16_t* in = (int16_t*)buffer;
	int32_t* out = (int32_t*)buffer;
	in += frames;
	out += frames;
	while (--frames >= 0)
		*--out = ((int32_t)(*--in)) << 16;
}

//-----------------------------------------------------------------------------
// float to int
//-----------------------------------------------------------------------------
const double fScaler16 = (double)0x7fffL;
const double fScaler24 = (double)0x7fffffL;
const double fScaler32 = (double)0x7fffffffL;

//-----------------------------------------------------------------------------
void ASIOConvertSamples::float32toInt16inPlace (float* buffer, int32_t frames)
{
	double sc = fScaler16 + .49999;
	int16_t* b = (int16_t*)buffer;
	while (--frames >= 0)
		*b++ = (int16_t)((double)(*buffer++) * sc);
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::float32toInt24inPlace (float* buffer, int32_t frames)
{
	double sc = fScaler24 + .49999;
	int32_t a;
	int8_t* b = (int8_t*)buffer;
	int8_t* aa = (int8_t*)&a;

	while (--frames >= 0)
	{
		a = (int32_t)((double)(*buffer++) * sc);
#if ASIO_LITTLE_ENDIAN
		*b++ = aa[3];
		*b++ = aa[2];
		*b++ = aa[1];
#else
		*b++ = aa[1];
		*b++ = aa[2];
		*b++ = aa[3];
#endif
	}
}

//-----------------------------------------------------------------------------
void ASIOConvertSamples::float32toInt32inPlace (float* buffer, int32_t frames)
{
	double sc = fScaler32 + .49999;
	int32_t* b = (int32_t*)buffer;
	while (--frames >= 0)
		*b++ = (int32_t)((double)(*buffer++) * sc);
}

//-----------------------------------------------------------------------------
