//! A view of the audio a plugin processes in place.

use std::marker::PhantomData;

/// The most channels a buffer can hold.
pub const MAX_CHANNELS: usize = 8;

/// One block of audio, one slice per channel, processed in place.
pub struct AudioBuffer<'a> {
    channels: [*mut f32; MAX_CHANNELS],
    num_channels: usize,
    num_samples: usize,
    _marker: PhantomData<&'a mut [f32]>,
}

impl<'a> AudioBuffer<'a> {
    /// Wraps channel slices of equal length. Useful for tests and offline processing.
    pub fn from_slices(slices: &'a mut [&mut [f32]]) -> Self {
        assert!(slices.len() <= MAX_CHANNELS, "too many channels");
        let num_samples = slices.first().map_or(0, |s| s.len());
        let mut channels = [std::ptr::null_mut(); MAX_CHANNELS];
        for (dst, s) in channels.iter_mut().zip(slices.iter_mut()) {
            assert_eq!(s.len(), num_samples, "channels must be the same length");
            *dst = s.as_mut_ptr();
        }
        Self {
            channels,
            num_channels: slices.len(),
            num_samples,
            _marker: PhantomData,
        }
    }

    /// Wraps raw channel pointers.
    ///
    /// # Safety
    /// Each pointer must be valid for `num_samples` reads and writes for `'a`, and no two may
    /// overlap.
    pub unsafe fn from_raw(ptrs: &[*mut f32], num_samples: usize) -> Self {
        let mut channels = [std::ptr::null_mut(); MAX_CHANNELS];
        let n = ptrs.len().min(MAX_CHANNELS);
        channels[..n].copy_from_slice(&ptrs[..n]);
        Self {
            channels,
            num_channels: n,
            num_samples,
            _marker: PhantomData,
        }
    }

    pub fn num_channels(&self) -> usize {
        self.num_channels
    }

    pub fn num_samples(&self) -> usize {
        self.num_samples
    }

    pub fn channel(&self, index: usize) -> &[f32] {
        assert!(index < self.num_channels);
        // SAFETY: the constructor's contract makes each pointer valid for `num_samples`.
        unsafe { std::slice::from_raw_parts(self.channels[index], self.num_samples) }
    }

    pub fn channel_mut(&mut self, index: usize) -> &mut [f32] {
        assert!(index < self.num_channels);
        // SAFETY: as above, and `&mut self` makes this the only live view of the channel.
        unsafe { std::slice::from_raw_parts_mut(self.channels[index], self.num_samples) }
    }

    /// Two channels at once, for stereo processing.
    pub fn stereo_mut(&mut self) -> Option<(&mut [f32], &mut [f32])> {
        if self.num_channels < 2 {
            return None;
        }
        // SAFETY: the two channels don't overlap, by the constructor's contract.
        unsafe {
            Some((
                std::slice::from_raw_parts_mut(self.channels[0], self.num_samples),
                std::slice::from_raw_parts_mut(self.channels[1], self.num_samples),
            ))
        }
    }

    /// Sets every sample to zero.
    pub fn clear(&mut self) {
        for c in 0..self.num_channels {
            self.channel_mut(c).fill(0.0);
        }
    }

    /// A view of `len` samples starting at `start`, for working in smaller chunks.
    pub fn slice_mut(&mut self, start: usize, len: usize) -> AudioBuffer<'_> {
        assert!(start + len <= self.num_samples);
        let mut channels = [std::ptr::null_mut(); MAX_CHANNELS];
        for (dst, src) in channels.iter_mut().zip(&self.channels[..self.num_channels]) {
            // SAFETY: start + len is within the channel.
            *dst = unsafe { src.add(start) };
        }
        AudioBuffer {
            channels,
            num_channels: self.num_channels,
            num_samples: len,
            _marker: PhantomData,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_and_slices() {
        let mut l = vec![1.0f32; 8];
        let mut r = vec![2.0f32; 8];
        let mut chans = [l.as_mut_slice(), r.as_mut_slice()];
        let mut buf = AudioBuffer::from_slices(&mut chans);
        assert_eq!((buf.num_channels(), buf.num_samples()), (2, 8));
        {
            let mut part = buf.slice_mut(4, 4);
            part.clear();
        }
        let (a, b) = buf.stereo_mut().unwrap();
        a[0] = 5.0;
        assert_eq!(b[7], 0.0);
        assert_eq!(buf.channel(0)[..5], [5.0, 1.0, 1.0, 1.0, 0.0]);
    }
}
