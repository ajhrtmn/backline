//------------------------------------------------------------------------
// Project     : ASIO SDK
//
// Category    : Helpers
// Filename    : host/asioconvertsamples.h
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

#pragma once
#include <cstdint>

class ASIOConvertSamples
{
public:
	ASIOConvertSamples ();
	~ASIOConvertSamples () = default;

	// format converters, input 32 bit integer
	// mono
	void convertMono8 (int32_t* source, int8_t* dest, int32_t frames);
	void convertMono8Unsigned (int32_t* source, uint8_t* dest, int32_t frames);
	void convertMono16 (int32_t* source, int16_t* dest, int32_t frames);
	void convertMono16SmallEndian (int32_t* source, int16_t* dest, int32_t frames);
	void convertMono24 (int32_t* source, int8_t* dest, int32_t frames);
	void convertMono24SmallEndian (int32_t* source, int8_t* dest, int32_t frames);

	// stereo interleaved
	void convertStereo8Interleaved (int32_t* left, int32_t* right, int8_t* dest, int32_t frames);
	void convertStereo8InterleavedUnsigned (int32_t* left, int32_t* right, uint8_t* dest, int32_t frames);
	void convertStereo16Interleaved (int32_t* left, int32_t* right, int16_t* dest, int32_t frames);
	void convertStereo16InterleavedSmallEndian (int32_t* left, int32_t* right, int16_t* dest, int32_t frames);
	void convertStereo24Interleaved (int32_t* left, int32_t* right, int8_t* dest, int32_t frames);
	void convertStereo24InterleavedSmallEndian (int32_t* left, int32_t* right, int8_t* dest, int32_t frames);

	// stereo split
	void convertStereo8 (int32_t* left, int32_t* right, int8_t* dLeft, int8_t* dRight, int32_t frames);
	void convertStereo8Unsigned (int32_t* left, int32_t* right, uint8_t* dLeft, uint8_t* dRight, int32_t frames);
	void convertStereo16 (int32_t* left, int32_t* right, int16_t* dLeft, int16_t* dRight, int32_t frames);
	void convertStereo16SmallEndian (int32_t* left, int32_t* right, int16_t* dLeft, int16_t* dRight,
	                                 int32_t frames);
	void convertStereo24 (int32_t* left, int32_t* right, int8_t* dLeft, int8_t* dRight, int32_t frames);
	void convertStereo24SmallEndian (int32_t* left, int32_t* right, int8_t* dLeft, int8_t* dRight,
	                                 int32_t frames);

	// integer in place conversions

	void int32msb16to16inPlace (int32_t* in, int32_t frames);
	void int32lsb16to16inPlace (int32_t* in, int32_t frames);
	void int32msb16shiftedTo16inPlace (int32_t* in1, int32_t frames, int32_t shift);
	void int24msbto16inPlace (uint8_t* in, int32_t frames);

	// integer to integer

	void shift32 (void* buffer, int32_t shiftAmount, int32_t targetByteWidth, bool reverseEndian,
	              int32_t frames);
	void reverseEndian (void* buffer, int32_t byteWidth, int32_t frames);

	void int32to16inPlace (void* buffer, int32_t frames);
	void int24to16inPlace (void* buffer, int32_t frames);
	void int32to24inPlace (void* buffer, int32_t frames);
	void int16to24inPlace (void* buffer, int32_t frames);
	void int24to32inPlace (void* buffer, int32_t frames);
	void int16to32inPlace (void* buffer, int32_t frames);

	// float to integer

	void float32toInt16inPlace (float* buffer, int32_t frames);
	void float32toInt24inPlace (float* buffer, int32_t frames);
	void float32toInt32inPlace (float* buffer, int32_t frames);
};
