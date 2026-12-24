use std::path::Path;
use crate::server::WRITING_FILES_BUF_LEN;

#[cfg(feature = "use_tokio_send")]
pub type FileChunkEditCallback = Box<dyn FnMut(&mut [u8]) + Send>;
#[cfg(not(feature = "use_tokio_send"))]
pub type FileChunkEditCallback = Box<dyn FnMut(&mut [u8])>;

/// helper struct to specify file sending response configurations
 pub struct FileRSender<'a>{
     pub path:&'a Path,
     pub buffer_size_for_reading_from_file_and_writing_to_stream:usize,
     pub range:Option<(Option<usize>,Option<usize>)>,
     pub edit_each_chunk:Option<FileChunkEditCallback>,
     pub (crate) file_size_should_encoded:usize,
     /// for setting custom content disposition
     pub content_disposition:Option<String>
 }


impl <'a> FileRSender<'a> {

    /// creating new file response config
    pub fn custom(path:&Path,
               buffer_size_for_reading_from_file_and_writing_to_stream:usize,
    )->FileRSender<'_>{

            FileRSender {
                path,
                buffer_size_for_reading_from_file_and_writing_to_stream,
                range:None,
                edit_each_chunk:None,
                content_disposition:None,
                file_size_should_encoded:50 * 1024
            }

    }

    pub fn get_file_that_require_encoding(&self)->usize{
        self.file_size_should_encoded
    }
    /// creating new file response with only path
    pub fn new(path:&str)->FileRSender<'_>{
        Self::custom(Path::new(path),WRITING_FILES_BUF_LEN)
    }

    /// setting edit each chunk function to encode data or bitwise shifting or whatever you want
    #[cfg(feature = "use_tokio_send")]
    pub fn set_edit_each_chunk(&mut self,callback:impl FnMut(&mut [u8]) + Send + 'static){
        self.edit_each_chunk = Some(Box::new(callback));
    }
    /// setting edit each chunk function to encode data or bitwise shifting or whatever you want
    #[cfg(not(feature = "use_tokio_send"))]
    pub fn set_edit_each_chunk(&mut self,callback:impl FnMut(&mut [u8]) + 'static){
        self.edit_each_chunk = Some(Box::new(callback));
    }
    /// to initiate range bytes
    /// and this is used to determine what is the start and the end of bytes that sending
    pub fn set_bytes_range(&mut self,start:Option<usize>,end:Option<usize>){
        self.range = Some((start,end));
    }


    #[cfg(feature = "encode_files")]
    pub fn when_files_size_should_be_encoded(&mut self,size:usize){
        self.file_size_should_encoded = size;
    }
    /// for setting custom content disposition
    pub fn set_content_disposition(&mut self,ct:&str){
        self.content_disposition = Some(ct.to_string());
    }
}


